#![forbid(unsafe_code)]

//! The operations of one package transaction and their report types.

use super::*;

/// Input for one transactional install or update request.
#[derive(Clone, Copy, Debug)]
pub struct PackageInstallRequest<'a> {
    /// User-selected package ids.
    pub requested_ids: &'a [&'a str],
    /// Caller-chosen stable transaction id.
    pub transaction_id: &'a str,
}

/// Successful package activation and the exact plan that was applied.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageInstallResult {
    pub(super) transaction_id: String,
    pub(super) plan: RepositoryPlan,
}

/// A Core release that has been activated and is awaiting its health check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoreUpdateActivation {
    pub(super) version: String,
}

impl CoreUpdateActivation {
    /// Version that is pending the external Core health check.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.version
    }
}

impl PackageInstallResult {
    /// Completed transaction id.
    #[must_use]
    pub fn transaction_id(&self) -> &str {
        &self.transaction_id
    }

    /// Activated exact dependency plan.
    #[must_use]
    pub fn plan(&self) -> &RepositoryPlan {
        &self.plan
    }
}

/// Filesystem/elevation seam used only around existing archive staging and activation owners.
pub trait PackageTransactionExecutor {
    /// Validates and stages a verified archive.
    fn stage(
        &mut self,
        archive_path: &Path,
        package_root: &Path,
        transaction_id: &str,
        trusted_keys: &[TrustedKey],
    ) -> Result<PathBuf, PackageFacadeError>;

    /// Activates one staged package through the existing owner.
    fn activate(
        &mut self,
        staged_root: &Path,
        package_root: &Path,
        trusted_keys: &[TrustedKey],
    ) -> Result<(), PackageFacadeError>;

    /// Restores deterministic safe state after a stage or activation fault.
    fn rollback(
        &mut self,
        package_root: &Path,
        transaction_id: &str,
    ) -> Result<(), PackageFacadeError>;
}

pub(super) struct LocalPackageTransactionExecutor;

impl PackageTransactionExecutor for LocalPackageTransactionExecutor {
    fn stage(
        &mut self,
        archive_path: &Path,
        package_root: &Path,
        transaction_id: &str,
        trusted_keys: &[TrustedKey],
    ) -> Result<PathBuf, PackageFacadeError> {
        stage_verified_archive(archive_path, package_root, transaction_id, trusted_keys)
    }

    fn activate(
        &mut self,
        staged_root: &Path,
        package_root: &Path,
        trusted_keys: &[TrustedKey],
    ) -> Result<(), PackageFacadeError> {
        activate_verified_staged_payload(staged_root, package_root, trusted_keys)
    }

    fn rollback(
        &mut self,
        package_root: &Path,
        transaction_id: &str,
    ) -> Result<(), PackageFacadeError> {
        fs::remove_dir_all(package_root.join("staging").join(transaction_id))
            .or_else(|error| {
                (error.kind() == std::io::ErrorKind::NotFound)
                    .then_some(())
                    .ok_or(error)
            })
            .map_err(|error| {
                PackageFacadeError::new("io_error", format!("staging rollback failed: {error}"))
            })
    }
}

/// Verification status returned by [`PackageCoreFacade::repair`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageRepairVerification {
    /// Lockfile, manifests, signatures, and owned payloads verified.
    Verified,
    /// Verification failed; the code identifies the first deterministic failing check.
    Failed {
        /// Stable error code from the existing repair owner.
        code: String,
    },
}

/// A safe action taken or surfaced by package repair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageRepairAction {
    /// Staging and archive-cache data was abandoned before activation and has been discarded.
    DiscardedIncompleteTransaction {
        /// Journal transaction id.
        transaction_id: String,
    },
    /// Activation status is ambiguous and needs an explicit follow-up repair after verification.
    RecoveryRequired {
        /// Journal transaction id.
        transaction_id: String,
    },
    /// An already committed transaction only had stale journal/cache residue.
    FinalizedCommittedTransaction {
        /// Journal transaction id.
        transaction_id: String,
    },
    /// An activation interrupted by a process exit was rolled back to its snapshot.
    RolledBackInterruptedActivation {
        /// Journal transaction id.
        transaction_id: String,
    },
    /// A version or manifest directory has no lockfile owner and is not deleted implicitly.
    UnownedPackageDirectory {
        /// Package-root-relative path requiring review.
        relative_path: String,
    },
}

/// Typed repair outcome without unrelated registration side effects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageRepairReport {
    pub(super) verification: PackageRepairVerification,
    pub(super) actions: Vec<PackageRepairAction>,
}

impl PackageRepairReport {
    /// Integrity verification result.
    #[must_use]
    pub fn verification(&self) -> &PackageRepairVerification {
        &self.verification
    }

    /// Safe reconciliation actions taken or follow-up actions required.
    #[must_use]
    pub fn actions(&self) -> &[PackageRepairAction] {
        &self.actions
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TransactionState {
    Prepared,
    Staged,
    Activating,
    Committed,
}

impl TransactionState {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Staged => "staged",
            Self::Activating => "activating",
            Self::Committed => "committed",
        }
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "prepared" => Some(Self::Prepared),
            "staged" => Some(Self::Staged),
            "activating" => Some(Self::Activating),
            "committed" => Some(Self::Committed),
            _ => None,
        }
    }
}
