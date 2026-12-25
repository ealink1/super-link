//! Atomic replacement of an installed application with a staged package.
//!
//! macOS and Linux exchange the live and candidate bundles atomically.
//! Windows uses two recoverable moves. Failure at first launch can roll back.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::copy::copy_file;
use crate::error::{Result, UpdateError};
use crate::package::read_package;
use crate::paths::{is_canonical_absolute, with_suffix};
use crate::prepare::STAGE_PREFIX;
use crate::scratch::Scratch;
use crate::swap::{move_directory, replace};

/// Local state database copied before the swap and restored on rollback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRestore {
    pub source: PathBuf,
    pub backup: PathBuf,
}

/// Everything needed to replace one installed bundle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyRequest {
    pub target: PathBuf,
    pub stage: PathBuf,
    pub backup: PathBuf,
    pub token: String,
    pub version: String,
    pub state: Option<StateRestore>,
}

impl ApplyRequest {
    /// Attaches a state database that must survive a failed upgrade.
    pub fn with_state(mut self, source: impl Into<PathBuf>, backup: impl Into<PathBuf>) -> Self {
        self.state = Some(StateRestore {
            source: source.into(),
            backup: backup.into(),
        });
        self
    }
}

/// Outcome of an attempted replacement; also written to `last-update.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub version: String,
    pub success: bool,
    pub rolled_back: bool,
    pub backup: PathBuf,
    pub message: String,
    pub time: DateTime<Utc>,
}

impl ApplyReport {
    fn new(request: &ApplyRequest) -> Self {
        Self {
            version: request.version.clone(),
            success: false,
            rolled_back: false,
            backup: request.backup.clone(),
            message: String::new(),
            time: Utc::now(),
        }
    }

    /// Called by the helper after the health handshake and successful report write.
    /// Never use a report path alone as authority to delete a directory.
    pub fn remove_previous_bundle(&self, request: &ApplyRequest) -> Result<()> {
        validate_paths(request)?;
        if !self.success
            || self.rolled_back
            || self.version != request.version
            || self.backup != request.backup
        {
            return Err(UpdateError::Request("unconfirmed update backup".into()));
        }
        let current = read_package(&request.target)?;
        let previous = read_package(&request.backup)?;
        if current.version != request.version
            || !crate::is_newer(&current.version, &previous.version)
        {
            return Err(UpdateError::Request("unexpected package versions".into()));
        }
        fs::remove_dir_all(&request.backup).map_err(UpdateError::io("remove previous application"))
    }

    /// Writes the report atomically with private permissions.
    pub fn write(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| UpdateError::Request("report path has no parent".into()))?;
        fs::create_dir_all(parent)
            .map_err(UpdateError::io(format!("create {}", parent.display())))?;
        let scratch = Scratch::create(parent, ".report-")?;
        let temporary = scratch.path().join("last-update.json");
        let mut raw = serde_json::to_vec_pretty(self)
            .map_err(|error| UpdateError::Request(error.to_string()))?;
        raw.push(b'\n');
        let mut file = fs::File::create(&temporary)
            .map_err(UpdateError::io(format!("create {}", temporary.display())))?;
        file.write_all(&raw)
            .map_err(UpdateError::io(format!("write {}", temporary.display())))?;
        file.sync_all()
            .map_err(UpdateError::io(format!("sync {}", temporary.display())))?;
        fs::rename(&temporary, path).map_err(UpdateError::io(format!("replace {}", path.display())))
    }
}

/// Validates paths, package identity and versions before anything moves.
pub fn validate_request(request: &ApplyRequest) -> Result<()> {
    validate_paths(request)?;
    if exists(&with_suffix(&request.stage, ".failed"))? {
        return Err(UpdateError::Request(
            "rollback destination already exists".into(),
        ));
    }
    if exists(&request.backup)? {
        return Err(UpdateError::Request(
            "update backup path already exists".into(),
        ));
    }
    let installed = read_package(&request.target)?;
    let staged = read_package(&request.stage)?;
    if staged.version != request.version {
        return Err(UpdateError::Request("staged version mismatch".into()));
    }
    if !crate::is_newer(&staged.version, &installed.version) {
        return Err(UpdateError::Request(
            "update must be newer than the installed version".into(),
        ));
    }
    if let Some(state) = &request.state {
        for path in [&state.source, &state.backup] {
            if !is_canonical_absolute(path) {
                return Err(UpdateError::Request(format!(
                    "{} must be an absolute canonical path",
                    path.display()
                )));
            }
        }
        if state.source == state.backup {
            return Err(UpdateError::Request(
                "state backup must differ from the state database".into(),
            ));
        }
        if exists(&state.backup)? {
            return Err(UpdateError::Request("state backup already exists".into()));
        }
    }
    Ok(())
}

fn validate_paths(request: &ApplyRequest) -> Result<()> {
    for path in [&request.target, &request.stage, &request.backup] {
        if !is_canonical_absolute(path) {
            return Err(UpdateError::Request(format!(
                "{} must be an absolute canonical path",
                path.display()
            )));
        }
    }
    if request.token.is_empty()
        || !request
            .token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(UpdateError::Request("invalid update identity".into()));
    }
    let parent = request
        .target
        .parent()
        .ok_or_else(|| UpdateError::Request("target has no parent directory".into()))?;
    if request.stage.parent() != Some(parent) || request.backup.parent() != Some(parent) {
        return Err(UpdateError::Request(
            "update staging and backup must be siblings of the target".into(),
        ));
    }
    if request.stage == request.target || request.backup == request.target {
        return Err(UpdateError::Request(
            "update staging and backup must be distinct from the target".into(),
        ));
    }
    let stage_name = request
        .stage
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if !stage_name.starts_with(STAGE_PREFIX) {
        return Err(UpdateError::Request("invalid update staging name".into()));
    }
    if request.backup != with_suffix(&request.target, &format!(".backup-{}", request.token)) {
        return Err(UpdateError::Request("invalid update backup path".into()));
    }
    Ok(())
}

/// Recover only the gap between the two renames, under the workspace lease.
/// Never retry a launch or replace an existing target during recovery.
pub fn recover_interrupted(request: &ApplyRequest) -> Result<Option<ApplyReport>> {
    validate_paths(request)?;
    if exists(&request.target)? || !exists(&request.backup)? {
        return Ok(None);
    }
    let stage = request
        .target
        .with_file_name(format!("{STAGE_PREFIX}{}", request.token));
    let failed = with_suffix(&stage, ".failed");
    if request.stage != stage || exists(&stage)? == exists(&failed)? {
        return Err(UpdateError::Request("ambiguous interrupted update".into()));
    }
    let candidate = if exists(&stage)? { stage } else { failed };
    let old = read_package(&request.backup)?;
    let new = read_package(&candidate)?;
    if new.version != request.version || !crate::is_newer(&new.version, &old.version) {
        return Err(UpdateError::Request(
            "interrupted update version mismatch".into(),
        ));
    }
    move_directory(&request.backup, &request.target).map_err(UpdateError::io(
        "recover interrupted application replacement",
    ))?;
    let mut report = ApplyReport::new(request);
    report.rolled_back = true;
    report.message = "Interrupted replacement recovered. Previous application restored.".into();
    Ok(Some(report))
}

/// Replaces the installed bundle with a validated staged one.
///
/// The previous bundle is kept beside the target as a backup; nothing is
/// deleted automatically.
pub fn apply_staged(request: &ApplyRequest) -> ApplyReport {
    apply_staged_with(request, |_| Ok(()))
}

/// Replaces the bundle and runs `launch`, rolling back if it fails.
///
/// `launch` is expected to start the new build and confirm its health. It must
/// not replace the running executable itself; in tests it is a closure.
pub fn apply_staged_with<F>(request: &ApplyRequest, launch: F) -> ApplyReport
where
    F: FnOnce(&ApplyRequest) -> Result<()>,
{
    apply_staged_guarded(request, launch, || Ok(()))
}

/// Reacquire exclusive access after a failed launch before touching the workspace.
pub fn apply_staged_guarded<F, G>(
    request: &ApplyRequest,
    launch: F,
    lock: impl FnOnce() -> Result<G>,
) -> ApplyReport
where
    F: FnOnce(&ApplyRequest) -> Result<()>,
{
    let mut report = ApplyReport::new(request);
    if let Err(error) = validate_request(request) {
        report.message = error.to_string();
        return report;
    }
    let saved = match request.state.as_ref().map(backup_state).transpose() {
        Ok(Some(saved)) => saved,
        Ok(_) => None,
        Err(error) => {
            report.message = format!("local state backup failed: {error}");
            return report;
        }
    };
    if let Err((error, restored)) = replace(&request.target, &request.stage, &request.backup) {
        report.rolled_back = restored;
        report.message = UpdateError::io("replace application")(error).to_string();
        return report;
    }
    if let Err(error) = launch(request) {
        match lock() {
            Ok(_guard) => rollback(request, saved, vec![error.to_string()], &mut report),
            Err(reason) => report.message = format!("{error}; rollback blocked: {reason}"),
        }
        return report;
    }
    report.success = true;
    report.message = "Application replaced successfully".into();
    report
}

fn rollback(
    request: &ApplyRequest,
    saved: Option<Snapshot<'_>>,
    mut messages: Vec<String>,
    report: &mut ApplyReport,
) {
    if let Some(state) = saved
        && let Err(error) = restore_state(state)
    {
        // Do not point an older binary at a potentially migrated database.
        // Both complete application bundles remain available for recovery.
        messages.push(error.to_string());
        report.message = messages.join("; ");
        return;
    }
    let failed = with_suffix(&request.stage, ".failed");
    if let Err((error, _)) = replace(&request.target, &request.backup, &failed) {
        messages.push(UpdateError::io("restore application")(error).to_string());
    } else {
        report.rolled_back = true;
    }
    report.message = messages.join("; ");
}

struct Snapshot<'a> {
    state: &'a StateRestore,
    digest: (u64, String),
}

fn backup_state(state: &StateRestore) -> Result<Option<Snapshot<'_>>> {
    // A Fyne workspace may name the store `state.sqlite`, a fresh Rust one
    // `state.db`; a request that points at an absent file has nothing to save.
    if !exists(&state.source)? {
        return Ok(None);
    }
    if !fs::symlink_metadata(&state.source)
        .map_err(UpdateError::io("inspect state"))?
        .is_file()
    {
        return Err(UpdateError::Request("invalid workspace file".into()));
    }
    let parent = state
        .backup
        .parent()
        .ok_or_else(|| UpdateError::Request("state backup has no parent".into()))?;
    fs::create_dir_all(parent).map_err(UpdateError::io("create backup directory"))?;
    let scratch = Scratch::create(parent, ".state-")?;
    let temporary = scratch.path().join("state");
    copy_file(&state.source, &temporary)?;
    let digest = crate::sha256_file(&state.source)?;
    if crate::sha256_file(&temporary)? != digest {
        return Err(UpdateError::Request("workspace snapshot mismatch".into()));
    }
    // Publish the synced file without clobbering an existing recovery copy.
    fs::hard_link(&temporary, &state.backup)
        .map_err(UpdateError::io("publish workspace backup"))?;
    Ok(Some(Snapshot { state, digest }))
}

fn restore_state(snapshot: Snapshot<'_>) -> Result<()> {
    let state = snapshot.state;
    if !fs::symlink_metadata(&state.backup)
        .map_err(UpdateError::io("inspect workspace backup"))?
        .is_file()
    {
        return Err(UpdateError::Request("invalid workspace backup".into()));
    }
    let parent = state
        .source
        .parent()
        .ok_or_else(|| UpdateError::Request("state database has no parent".into()))?;
    let scratch = Scratch::create(parent, ".restore-")?;
    let temporary = scratch.path().join("state");
    copy_file(&state.backup, &temporary)?;
    if crate::sha256_file(&temporary)? != snapshot.digest {
        return Err(UpdateError::Request(
            "workspace backup verification failed".into(),
        ));
    }
    // Do not unlink a live database on a failed replace. Keep each sidecar
    // recoverable until the main file has been replaced on the same volume.
    let mut moved = Vec::new();
    let replace = (|| -> Result<()> {
        for suffix in ["-wal", "-shm", "-journal"] {
            let original = with_suffix(&state.source, suffix);
            if !exists(&original)? {
                continue;
            }
            let saved = with_suffix(&temporary, suffix);
            if !fs::symlink_metadata(&original)
                .map_err(UpdateError::io("inspect sidecar"))?
                .is_file()
            {
                return Err(UpdateError::Request("invalid workspace sidecar".into()));
            }
            fs::rename(&original, &saved).map_err(UpdateError::io("isolate workspace sidecar"))?;
            moved.push((original, saved));
        }
        fs::rename(&temporary, &state.source).map_err(UpdateError::io(format!(
            "restore {}",
            state.source.display()
        )))
    })();
    if replace.is_err() {
        for (original, saved) in moved.into_iter().rev() {
            if fs::rename(saved, original).is_err() {
                let location = scratch.keep().display().to_string();
                return Err(UpdateError::Request(format!(
                    "workspace sidecar recovery required in {location}"
                )));
            }
        }
    }
    replace
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(UpdateError::io(format!("inspect {}", path.display()))(
            error,
        )),
    }
}
