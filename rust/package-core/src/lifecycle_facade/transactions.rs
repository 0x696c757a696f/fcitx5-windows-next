#![forbid(unsafe_code)]

//! The transaction journal: snapshots, rollback and repair of interrupted operations.

use super::*;

impl PackageCoreFacade {
    pub(super) fn transaction_state_path(&self, transaction_id: &str) -> PathBuf {
        self.package_root()
            .join("transactions")
            .join(format!("{transaction_id}.state"))
    }

    pub(super) fn transaction_snapshot_path(&self, transaction_id: &str) -> PathBuf {
        self.package_root()
            .join("transactions")
            .join(format!("{transaction_id}.backup"))
    }

    pub(super) fn ensure_transaction_paths_available(
        &self,
        transaction_id: &str,
    ) -> Result<(), PackageFacadeError> {
        if self.transaction_state_path(transaction_id).exists()
            || self.transaction_snapshot_path(transaction_id).exists()
        {
            return Err(PackageFacadeError::new(
                "transaction_exists",
                "package transaction is already in progress",
            ));
        }
        Ok(())
    }

    /// Takes the cross-process lock every operation that changes installed packages holds.
    ///
    /// The operating system releases it when the owning process exits, including when the
    /// settings app gives up on a slow install and kills it, so a lock is never left behind.
    pub(super) fn lock_transactions(&self) -> Result<fs::File, PackageFacadeError> {
        let package_root = self.package_root();
        fs::create_dir_all(&package_root).map_err(|error| {
            PackageFacadeError::new("io_error", format!("package root creation failed: {error}"))
        })?;
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(package_root.join("transactions.lock"))
            .map_err(|error| {
                PackageFacadeError::new(
                    "io_error",
                    format!("package transaction lock failed: {error}"),
                )
            })?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(fs::TryLockError::WouldBlock) => Err(PackageFacadeError::new(
                "transaction_busy",
                "another package operation is still running",
            )),
            Err(fs::TryLockError::Error(error)) => Err(PackageFacadeError::new(
                "io_error",
                format!("package transaction lock failed: {error}"),
            )),
        }
    }

    /// Records what a rollback needs without copying package payloads.
    ///
    /// Activation only adds new version directories and rewrites manifests and
    /// `packages.lock`; existing version directories are never changed in place. The snapshot
    /// therefore lists the version directories that exist and copies only the small metadata,
    /// so its cost no longer grows with every installed plugin.
    pub(super) fn create_transaction_snapshot(
        &self,
        transaction_id: &str,
    ) -> Result<(), PackageFacadeError> {
        let package_root = self.package_root();
        let snapshot = self.transaction_snapshot_path(transaction_id);
        fs::create_dir(&snapshot).map_err(|error| {
            PackageFacadeError::new(
                "io_error",
                format!("transaction snapshot creation failed: {error}"),
            )
        })?;
        let result = (|| {
            let listing = list_version_directories(&package_root.join("versions"))?;
            write_atomic_file(&snapshot.join(VERSION_LISTING), listing.as_bytes())?;
            copy_optional_tree(&package_root.join("manifests"), &snapshot.join("manifests"))?;
            copy_optional_file(
                &package_root.join("packages.lock"),
                &snapshot.join("packages.lock"),
            )?;
            Ok::<(), std::io::Error>(())
        })();
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&snapshot);
            return Err(PackageFacadeError::new(
                "io_error",
                format!("transaction snapshot failed: {error}"),
            ));
        }
        Ok(())
    }

    pub(super) fn restore_transaction_snapshot(
        &self,
        transaction_id: &str,
    ) -> Result<(), PackageFacadeError> {
        let package_root = self.package_root();
        let snapshot = self.transaction_snapshot_path(transaction_id);
        let listing = fs::read_to_string(snapshot.join(VERSION_LISTING)).map_err(|_| {
            PackageFacadeError::new("recovery_required", "transaction snapshot is missing")
        })?;
        remove_unlisted_version_directories(&package_root.join("versions"), &listing).map_err(
            |error| {
                PackageFacadeError::new(
                    "io_error",
                    format!("new package versions removal failed: {error}"),
                )
            },
        )?;
        remove_path_if_present(&package_root.join("manifests")).map_err(|error| {
            PackageFacadeError::new(
                "io_error",
                format!("old package manifests removal failed: {error}"),
            )
        })?;
        remove_path_if_present(&package_root.join("packages.lock")).map_err(|error| {
            PackageFacadeError::new(
                "io_error",
                format!("old package lock removal failed: {error}"),
            )
        })?;
        copy_optional_tree(&snapshot.join("manifests"), &package_root.join("manifests")).map_err(
            |error| {
                PackageFacadeError::new(
                    "io_error",
                    format!("package manifests restore failed: {error}"),
                )
            },
        )?;
        copy_optional_file(
            &snapshot.join("packages.lock"),
            &package_root.join("packages.lock"),
        )
        .map_err(|error| {
            PackageFacadeError::new("io_error", format!("packages.lock restore failed: {error}"))
        })?;
        Ok(())
    }

    pub(super) fn write_transaction_state(
        &self,
        transaction_id: &str,
        state: TransactionState,
    ) -> Result<(), PackageFacadeError> {
        let path = self.transaction_state_path(transaction_id);
        if path.exists() && state == TransactionState::Prepared {
            return Err(PackageFacadeError::new(
                "transaction_exists",
                "package transaction is already in progress",
            ));
        }
        let text = format!(
            "format_version=1\ntransaction={transaction_id}\nstate={}\n",
            state.as_str()
        );
        write_atomic_file(&path, text.as_bytes()).map_err(|error| {
            PackageFacadeError::new(
                "io_error",
                format!("transaction state write failed: {error}"),
            )
        })
    }

    pub(super) fn cleanup_transaction_artifacts(&self, transaction_id: &str) {
        let package_root = self.package_root();
        let _ = fs::remove_dir_all(package_root.join("staging").join(transaction_id));
        let _ = fs::remove_dir_all(self.transaction_snapshot_path(transaction_id));
        let _ = fs::remove_file(self.transaction_state_path(transaction_id));
        let cache = package_root.join("archive-cache");
        if let Ok(entries) = fs::read_dir(cache) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name
                    .to_string_lossy()
                    .starts_with(&format!("{transaction_id}-"))
                {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }

    /// Settles journals left by a process that stopped mid-transaction. Callers hold the
    /// transaction lock, so no journal here belongs to a running operation.
    pub(super) fn reconcile_transaction_journals(
        &self,
    ) -> Result<Vec<PackageRepairAction>, PackageFacadeError> {
        let root = self.package_root().join("transactions");
        if !root.exists() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&root).map_err(|error| {
            PackageFacadeError::new(
                "io_error",
                format!("transaction inspection failed: {error}"),
            )
        })?;
        // State and lockfile writes that never reached their rename.
        crate::remove_abandoned_temporary_files(&root);
        crate::remove_abandoned_temporary_files(&self.package_root());
        let mut journals = BTreeSet::new();
        let mut snapshots = BTreeSet::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                PackageFacadeError::new(
                    "io_error",
                    format!("transaction inspection failed: {error}"),
                )
            })?;
            let path = entry.path();
            let Some(transaction_id) = path
                .file_stem()
                .and_then(|name| name.to_str())
                .filter(|id| PackageId::parse(id).is_ok())
                .map(str::to_owned)
            else {
                continue;
            };
            match path.extension().and_then(|extension| extension.to_str()) {
                Some("state") => {
                    journals.insert(transaction_id);
                }
                Some("backup") => {
                    snapshots.insert(transaction_id);
                }
                _ => {}
            }
        }
        let actions = journals
            .iter()
            .map(|transaction_id| self.settle_transaction(transaction_id))
            .collect();
        // The journal is written before the snapshot and removed after it, so a snapshot
        // without a journal is the remains of an interrupted cleanup.
        for transaction_id in snapshots.difference(&journals) {
            let _ = fs::remove_dir_all(self.transaction_snapshot_path(transaction_id));
        }
        Ok(actions)
    }

    /// Settles the journal of one transaction whose process is gone.
    pub(super) fn settle_transaction(&self, transaction_id: &str) -> PackageRepairAction {
        let transaction_id_owned = transaction_id.to_owned();
        match read_transaction_state(self.transaction_state_path(transaction_id), transaction_id) {
            Ok(TransactionState::Prepared | TransactionState::Staged) => {
                self.cleanup_transaction_artifacts(transaction_id);
                PackageRepairAction::DiscardedIncompleteTransaction {
                    transaction_id: transaction_id_owned,
                }
            }
            Ok(TransactionState::Activating) => {
                if self.restore_transaction_snapshot(transaction_id).is_ok() {
                    self.cleanup_transaction_artifacts(transaction_id);
                    PackageRepairAction::RolledBackInterruptedActivation {
                        transaction_id: transaction_id_owned,
                    }
                } else {
                    PackageRepairAction::RecoveryRequired {
                        transaction_id: transaction_id_owned,
                    }
                }
            }
            Ok(TransactionState::Committed) => {
                self.cleanup_transaction_artifacts(transaction_id);
                PackageRepairAction::FinalizedCommittedTransaction {
                    transaction_id: transaction_id_owned,
                }
            }
            Err(_) => PackageRepairAction::RecoveryRequired {
                transaction_id: transaction_id_owned,
            },
        }
    }

    /// Clears what an earlier, killed run of the same transaction left behind, so that it
    /// cannot block this one. Journals of other transactions are left for Repair.
    pub(super) fn settle_abandoned_transaction(&self, transaction_id: &str) {
        crate::remove_abandoned_temporary_files(&self.package_root().join("transactions"));
        crate::remove_abandoned_temporary_files(&self.package_root());
        if self.transaction_state_path(transaction_id).exists() {
            let _ = self.settle_transaction(transaction_id);
        } else {
            // The journal is written before the snapshot and removed after it.
            let _ = fs::remove_dir_all(self.transaction_snapshot_path(transaction_id));
        }
    }

    pub(super) fn inspect_unowned_package_directories(
        &self,
    ) -> Result<Vec<PackageRepairAction>, PackageFacadeError> {
        let lock = read_installed_lockfile(self.package_root())
            .map_err(|error| PackageFacadeError::new(error.code(), error.to_string()))?;
        let owned = lock
            .iter()
            .map(|entry| entry.id().as_str().to_owned())
            .collect::<BTreeSet<_>>();
        let mut actions = Vec::new();
        for root in ["versions", "manifests"] {
            let path = self.package_root().join(root);
            if !path.exists() {
                continue;
            }
            for entry in fs::read_dir(path).map_err(|error| {
                PackageFacadeError::new(
                    "io_error",
                    format!("payload ownership inspection failed: {error}"),
                )
            })? {
                let entry = entry.map_err(|error| {
                    PackageFacadeError::new(
                        "io_error",
                        format!("payload ownership inspection failed: {error}"),
                    )
                })?;
                let name = entry.file_name().to_string_lossy().to_string();
                if entry.path().is_dir() && !owned.contains(&name) {
                    actions.push(PackageRepairAction::UnownedPackageDirectory {
                        relative_path: format!("{root}/{name}"),
                    });
                }
            }
        }
        Ok(actions)
    }
}
