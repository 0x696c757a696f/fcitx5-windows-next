#![forbid(unsafe_code)]

//! Edits, commands and errors of the configuration store.

use super::*;

/// The settings exposed for mutation through the shared Config Core.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEdit {
    /// Sets the UI display language.
    UiLanguage(String),
    /// Turns the hint beside the caret after a mode switch on or off.
    UiModeHint(bool),
    /// Sets the appearance mode.
    AppearanceMode(String),
    /// Sets the selected theme ID.
    Theme(String),
    /// Sets the candidate layout type
    /// (`automatic`/`stacked`/`flow`/`scroll`/`vertical_text`).
    CandidateLayoutType(String),
    /// Sets the scroll viewport direction.
    CandidateScrollDirection(ScrollDirection),
    /// Sets the vertical-text column order.
    CandidateVerticalTextColumnDirection(VerticalTextColumnDirection),
    /// Sets the candidate page size.
    CandidatePageSize(u8),
    /// Sets the candidate maximum width in DIP.
    CandidateMaxWidthDip(f32),
    /// Sets the scroll candidate cell width in DIP.
    CandidateScrollCellWidthDip(f32),
    /// Sets the candidate opacity.
    CandidateOpacity(f32),
    /// Sets the candidate preedit presentation mode.
    CandidatePreeditMode(String),
    /// Sets candidate font fallbacks.
    CandidateFontFamilies(Vec<String>),
    /// Sets the candidate font size in DIP.
    CandidateFontSizeDip(f32),
    /// Sets the enabled input methods in activation order and the default one.
    InputMethods {
        /// Enabled input-method IDs in activation order.
        enabled: Vec<String>,
        /// Default input-method ID; must be one of `enabled`.
        default: String,
    },
    /// Sets the hotkey that toggles between the keyboard and the default input method.
    HotkeyToggleInputMethod(String),
    /// Sets the hotkey that switches to the next enabled input method.
    HotkeyNextInputMethod(String),
}

/// Identifies an override that can be reset to inherited defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigField {
    /// Resets every mutable override.
    All,
    /// Resets the UI language.
    UiLanguage,
    /// Resets the mode hint switch.
    UiModeHint,
    /// Resets the appearance mode.
    AppearanceMode,
    /// Resets the theme.
    Theme,
    /// Resets the candidate layout type.
    CandidateLayoutType,
    /// Resets the scroll viewport direction.
    CandidateScrollDirection,
    /// Resets the vertical-text column order.
    CandidateVerticalTextColumnDirection,
    /// Resets the candidate page size.
    CandidatePageSize,
    /// Resets the candidate maximum width.
    CandidateMaxWidthDip,
    /// Resets the scroll candidate cell width.
    CandidateScrollCellWidthDip,
    /// Resets the candidate opacity.
    CandidateOpacity,
    /// Resets the candidate preedit presentation mode.
    CandidatePreeditMode,
    /// Resets all candidate geometry overrides.
    CandidateGeometry,
    /// Resets all candidate label overrides.
    CandidateLabel,
    /// Resets UI font fallbacks.
    UiFontFamilies,
    /// Resets candidate font fallbacks.
    CandidateFontFamilies,
    /// Resets the candidate font size.
    CandidateFontSizeDip,
    /// Resets the candidate font weight.
    CandidateFontWeight,
    /// Resets annotation font overrides.
    AnnotationFont,
    /// Resets monospace font fallbacks.
    MonospaceFontFamilies,
}

/// A GUI or CLI action interpreted by the same Config Core contract.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigCommand {
    /// Returns the resolved Draft snapshot.
    Get,
    /// Edits Draft without writing a file.
    Set(ConfigEdit),
    /// Validates the complete Draft.
    Validate,
    /// Returns the differences between Current and Draft.
    Diff,
    /// Removes an override from Draft.
    Reset(ConfigField),
    /// Parses an imported sparse configuration into Draft.
    Import(String),
    /// Serializes Draft without writing a file.
    Export,
    /// Inspects recovery state without modifying any file.
    Doctor,
}

/// The typed result of a Config command.
#[derive(Clone, Debug, PartialEq)]
pub enum CommandOutput {
    /// A resolved Draft snapshot.
    Snapshot(Box<ConfigSnapshot>),
    /// A validated command produced no data.
    Valid,
    /// The current Draft differences.
    Diff(Vec<ConfigDiff>),
    /// A sparse TOML export.
    Export(String),
    /// Read-only recovery diagnostics.
    Doctor(RecoverySource),
}

/// A user-visible field change between Current and Draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigDiff {
    /// The changed field.
    pub field: ConfigField,
}

/// A deterministic simulated failure point used by contract tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitFault {
    /// Performs the normal staged commit.
    None,
    /// Fails while writing the Current staging file.
    StagedWrite,
    /// Fails while flushing the Current staging file.
    StagedFlush,
    /// Simulates a changed staged file before reread validation.
    RereadMismatch,
    /// Fails while replacing the last-known-good record.
    LastKnownGoodReplace,
    /// Fails while replacing Current.
    CurrentReplace,
}

/// Where a valid startup configuration was recovered from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverySource {
    /// The committed Current file validated successfully.
    Current,
    /// Current was unusable and the last-known-good record validated successfully.
    LastKnownGood,
    /// Neither persisted record was usable, so compiled safe defaults were selected.
    SafeDefaults,
}

/// A recovered Config Core and its source.
#[derive(Debug)]
pub struct Recovery {
    /// The usable Core state selected during recovery.
    pub core: ConfigCore,
    /// The selected recovery source.
    pub source: RecoverySource,
}

/// Inputs for one fully resolved Candidate visual snapshot.
///
/// The selected Config source is Current, then last-known-good, then compiled
/// defaults unless `safe_mode` explicitly requests the compiled defaults.
#[derive(Clone, Copy, Debug)]
pub struct VisualSnapshotRequest<'a> {
    pub(super) current_path: &'a Path,
    pub(super) installation_root: &'a Path,
    pub(super) data_root: &'a Path,
    pub(super) safe_mode: bool,
    pub(super) system_dark: bool,
}

impl<'a> VisualSnapshotRequest<'a> {
    /// Creates a request for a resolved Candidate visual snapshot.
    #[must_use]
    pub const fn new(
        current_path: &'a Path,
        installation_root: &'a Path,
        data_root: &'a Path,
        safe_mode: bool,
        system_dark: bool,
    ) -> Self {
        Self {
            current_path,
            installation_root,
            data_root,
            safe_mode,
            system_dark,
        }
    }
}

/// A recovered Candidate visual snapshot and the Config source selected for it.
#[derive(Clone, Debug, PartialEq)]
pub struct VisualSnapshot {
    pub(super) snapshot: ConfigSnapshot,
    pub(super) recovery_source: RecoverySource,
}

impl VisualSnapshot {
    /// Returns the fully resolved visual configuration.
    #[must_use]
    pub fn snapshot(&self) -> &ConfigSnapshot {
        &self.snapshot
    }

    /// Returns the Current/LKG/default source used for this snapshot.
    #[must_use]
    pub const fn recovery_source(&self) -> RecoverySource {
        self.recovery_source
    }
}

/// Errors returned by Config Core.
#[derive(Debug)]
pub enum ConfigError {
    /// A user-provided configuration value is invalid.
    Validation { message: String },
    /// TOML input could not be parsed.
    Parse { message: String },
    /// A bounded file operation failed.
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    /// A staged reread did not reproduce the validated Draft.
    RereadMismatch,
    /// A deterministic contract-test fault was selected.
    InjectedFault { stage: &'static str },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation { message } => write!(formatter, "invalid configuration: {message}"),
            Self::Parse { message } => write!(formatter, "invalid configuration TOML: {message}"),
            Self::Io {
                operation,
                path,
                source,
            } => write!(
                formatter,
                "failed to {operation} {}: {source}",
                path.display()
            ),
            Self::RereadMismatch => write!(formatter, "staged configuration did not match Draft"),
            Self::InjectedFault { stage } => {
                write!(formatter, "injected configuration failure at {stage}")
            }
        }
    }
}

impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
