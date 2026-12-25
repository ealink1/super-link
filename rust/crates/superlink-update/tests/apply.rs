mod common;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use common::*;
use superlink_update::{
    ApplyRequest, UpdateError, apply_staged, apply_staged_with, prepare_update, validate_request,
};

fn package_path(temp: &TempDir) -> PathBuf {
    temp.join("SuperLink")
}

fn request(target: &Path, stage: PathBuf, token: &str, version: &str) -> ApplyRequest {
    ApplyRequest {
        backup: target.with_file_name(format!(
            "{}.backup-{token}",
            target.file_name().expect("name").to_string_lossy()
        )),
        target: target.to_path_buf(),
        stage,
        token: token.to_owned(),
        version: version.to_owned(),
        state: None,
    }
}

fn staged(temp: &TempDir, target: &Path, token: &str, version: &str) -> PathBuf {
    let stage = target.with_file_name(format!(".superlink-stage-{token}"));
    create_package(&stage, version, platform());
    let _ = temp;
    stage
}

fn zip_package(root: &Path, prefix: &str, archive: &Path) {
    let file = fs::File::create(archive).expect("create zip");
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755);
    writer
        .add_directory(format!("{prefix}/"), options)
        .expect("directory");
    for relative in ["superlink.package.json", "superlink", "update-helper"] {
        writer
            .start_file(format!("{prefix}/{relative}"), options)
            .expect("start file");
        writer
            .write_all(&fs::read(root.join(relative)).expect("read source"))
            .expect("write entry");
    }
    writer.finish().expect("finish zip");
}

#[test]
fn apply_staged_replaces_the_application() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let request = request(&target, stage.clone(), "abc", "0.2.0");

    validate_request(&request).expect("request validates");
    let report = apply_staged(&request);

    assert!(report.success, "{}", report.message);
    assert!(!report.rolled_back);
    assert_eq!(report.version, "0.2.0");
    assert!(
        fs::read_to_string(target.join("superlink"))
            .expect("new binary")
            .contains("0.2.0")
    );
    assert!(
        fs::read_to_string(request.backup.join("superlink"))
            .expect("old binary")
            .contains("0.1.0")
    );
    assert!(!stage.exists());
}

#[test]
fn cleanup_requires_matching_success_and_removes_only_this_backup() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let other = temp.join("SuperLink.backup-other");
    create_package(&other, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let request = request(&target, stage, "abc", "0.2.0");
    let report = apply_staged_with(&request, |req| {
        assert!(req.backup.join("superlink").exists());
        Ok(())
    });
    let mut failed = report.clone();
    failed.success = false;
    assert!(failed.remove_previous_bundle(&request).is_err());
    let mut rolled_back = report.clone();
    rolled_back.rolled_back = true;
    assert!(rolled_back.remove_previous_bundle(&request).is_err());
    let mut wrong = request.clone();
    wrong.backup = other.clone();
    assert!(report.remove_previous_bundle(&wrong).is_err());
    assert!(request.backup.exists());
    report.write(&temp.join("last-update.json")).unwrap();
    report.remove_previous_bundle(&request).unwrap();
    assert!(!request.backup.exists());
    assert!(target.join("superlink").exists());
    assert!(other.join("superlink").exists());
}

#[test]
fn incoming_helper_is_used_instead_of_the_installed_old_helper() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.2.9", platform());
    let stage = staged(&temp, &target, "new-helper", "0.2.10");
    fs::write(target.join("update-helper"), b"old helper without cleanup").unwrap();
    fs::write(stage.join("update-helper"), b"new helper with cleanup").unwrap();
    let mut request = request(&target, stage.clone(), "new-helper", "0.2.10");
    let helper = superlink_update::staged_helper(&request).unwrap();
    assert_eq!(helper, stage.join("update-helper"));
    assert_eq!(fs::read(helper).unwrap(), b"new helper with cleanup");
    request.version = "0.2.11".into();
    assert!(superlink_update::staged_helper(&request).is_err());
}

#[test]
fn apply_staged_refuses_an_existing_backup() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let request = request(&target, stage, "abc", "0.2.0");
    common::write_file(&request.backup.join("keep.txt"), b"x");

    let report = apply_staged(&request);

    assert!(!report.success);
    assert!(
        report.message.contains("already exists"),
        "{}",
        report.message
    );
    assert!(
        fs::read_to_string(target.join("superlink"))
            .expect("original binary")
            .contains("0.1.0")
    );
}

#[test]
fn apply_staged_refuses_a_stage_outside_the_target_directory() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = temp.join("elsewhere/.superlink-stage-abc");
    create_package(&stage, "0.2.0", platform());
    let request = request(&target, stage, "abc", "0.2.0");

    let error = validate_request(&request).expect_err("siblings required");

    assert!(matches!(error, UpdateError::Request(_)));
}

#[test]
fn apply_staged_refuses_a_version_mismatch() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let request = request(&target, stage, "abc", "0.3.0");

    let error = validate_request(&request).expect_err("version mismatch");

    assert!(matches!(error, UpdateError::Request(_)));
}

#[test]
fn apply_staged_rolls_back_when_the_new_build_fails() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let request = request(&target, stage.clone(), "abc", "0.2.0");

    let report = apply_staged_with(&request, |_| {
        Err(UpdateError::Request(
            "new build exited during startup".into(),
        ))
    });

    assert!(!report.success);
    assert!(report.rolled_back, "{}", report.message);
    assert!(
        report.message.contains("new build exited"),
        "{}",
        report.message
    );
    assert!(
        fs::read_to_string(target.join("superlink"))
            .expect("restored binary")
            .contains("0.1.0")
    );
    assert!(!request.backup.exists());
    let failed = PathBuf::from(format!("{}.failed", stage.display()));
    assert!(failed.join("superlink").exists());
}

#[test]
fn apply_staged_restores_local_state_after_a_failed_launch() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let state = temp.join("data/state.sqlite");
    let state_backup = temp.join("updates/state-abc.sqlite");
    common::write_file(&state, b"old-state");
    let request = request(&target, stage, "abc", "0.2.0").with_state(&state, &state_backup);

    let report = apply_staged_with(&request, |request| {
        let source = &request.state.as_ref().expect("state").source;
        common::write_file(source, b"migrated-state");
        Err(UpdateError::Request("health check failed".into()))
    });

    assert!(report.rolled_back, "{}", report.message);
    assert_eq!(fs::read(&state).expect("state"), b"old-state");
    assert!(
        fs::read_to_string(target.join("superlink"))
            .expect("restored binary")
            .contains("0.1.0")
    );
}

#[test]
fn prepare_update_stages_a_downloaded_archive() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let source = temp.join("build/SuperLink");
    create_package(&source, "0.2.0", platform());
    let archive = temp.join("downloads/SuperLink_0.2.0.zip");
    fs::create_dir_all(archive.parent().expect("parent")).expect("create downloads");
    zip_package(&source, "SuperLink", &archive);
    let updates = temp.join("updates");

    let request = prepare_update(&archive, &updates, &target, "0.2.0").expect("prepare");

    assert_eq!(request.version, "0.2.0");
    assert_eq!(
        fs::canonicalize(&request.target).expect("target"),
        fs::canonicalize(&target).expect("target")
    );
    assert!(request.stage.join("superlink.package.json").exists());
    assert!(!request.backup.exists());
    validate_request(&request).expect("prepared request validates");

    let report = apply_staged(&request);

    assert!(report.success, "{}", report.message);
    assert!(
        fs::read_to_string(target.join("superlink"))
            .expect("updated binary")
            .contains("0.2.0")
    );
}

#[test]
fn prepare_update_rejects_a_version_mismatch() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let source = temp.join("build/SuperLink");
    create_package(&source, "0.2.0", platform());
    let archive = temp.join("downloads/SuperLink_0.2.0.zip");
    fs::create_dir_all(archive.parent().expect("parent")).expect("create downloads");
    zip_package(&source, "SuperLink", &archive);

    let error = prepare_update(&archive, &temp.join("updates"), &target, "0.3.0")
        .expect_err("version mismatch");

    assert!(matches!(error, UpdateError::Request(_)));
}

#[test]
fn prepare_update_rejects_an_archive_with_two_roots() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let archive = temp.join("downloads/bad.zip");
    fs::create_dir_all(archive.parent().expect("parent")).expect("create downloads");
    let file = fs::File::create(&archive).expect("create zip");
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    writer.start_file("a/readme.txt", options).expect("file");
    writer.write_all(b"a").expect("write");
    writer.start_file("b/readme.txt", options).expect("file");
    writer.write_all(b"b").expect("write");
    writer.finish().expect("finish");

    let error =
        prepare_update(&archive, &temp.join("updates"), &target, "0.2.0").expect_err("two roots");

    assert!(matches!(error, UpdateError::Archive(_)));
}

#[test]
fn apply_report_is_written_as_json() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let request = request(&target, stage, "abc", "0.2.0");
    let report = apply_staged(&request);
    let path = temp.join("updates/last-update.json");

    report.write(&path).expect("write report");

    let raw = fs::read_to_string(&path).expect("read report");
    assert!(raw.contains("\"rolledBack\""), "{raw}");
    assert!(raw.contains("\"success\": true"), "{raw}");
}

#[test]
fn refuses_stale_candidate_even_if_the_request_matches_it() {
    for candidate in ["0.2.0-rc.2", "0.2.0", "bogus"] {
        let temp = TempDir::new();
        let target = package_path(&temp);
        create_package(&target, "0.2.0", platform());
        let stage = staged(&temp, &target, "same", candidate);
        let request = request(&target, stage, "same", candidate);
        assert!(!apply_staged(&request).success);
        assert!(target.is_dir() && !request.backup.exists());
    }
}

#[test]
fn failed_state_replacement_preserves_database_and_wal() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let state = temp.join("data/state.db");
    let backup = temp.join("updates/pre.db");
    common::write_file(&state, b"old");
    let request = request(&target, stage, "abc", "0.2.0").with_state(&state, &backup);
    let wal = temp.join("data/state.db-wal");
    let report = apply_staged_with(&request, |_| {
        common::write_file(&state, b"new");
        common::write_file(&wal, b"pending");
        fs::create_dir(temp.join("data/state.db-shm")).unwrap();
        Err(UpdateError::Request("failed launch".into()))
    });
    assert!(!report.success && !report.rolled_back);
    assert!(fs::read(state).unwrap() == b"new");
    assert!(fs::read(wal).unwrap() == b"pending");
    assert!(fs::read(backup).unwrap() == b"old");
}

#[test]
fn losing_the_state_backup_cannot_report_a_complete_rollback() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let state = temp.join("data/state.db");
    let backup = temp.join("updates/pre.db");
    common::write_file(&state, b"old");
    let request = request(&target, stage, "abc", "0.2.0").with_state(&state, &backup);
    let report = apply_staged_with(&request, |_| {
        fs::remove_file(&backup).unwrap();
        Err(UpdateError::Request("lost backup".into()))
    });
    assert!(!report.success && !report.rolled_back);
}

#[test]
fn corrupted_snapshot_never_replaces_live_data_or_wal() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let state = temp.join("data/state.db");
    let wal = temp.join("data/state.db-wal");
    let backup = temp.join("updates/pre.db");
    common::write_file(&state, b"old");
    let req = request(&target, stage, "abc", "0.2.0").with_state(&state, &backup);
    let report = apply_staged_with(&req, |_| {
        common::write_file(&state, b"new");
        common::write_file(&wal, b"pending");
        common::write_file(&backup, b"bad");
        Err(UpdateError::Request("failed launch".into()))
    });
    assert!(!report.success && !report.rolled_back);
    assert!(report.message.contains("verification failed"));
    assert_eq!(
        superlink_update::read_package(&target).unwrap().version,
        "0.2.0"
    );
    assert_eq!(
        superlink_update::read_package(&req.backup).unwrap().version,
        "0.1.0"
    );
    assert_eq!(fs::read(state).unwrap(), b"new");
    assert_eq!(fs::read(wal).unwrap(), b"pending");
}

#[test]
fn recovery_requires_unambiguous_paths_and_matching_versions() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let mut req = request(&target, stage, "abc", "0.2.0");
    let failed = temp.join(".superlink-stage-abc.failed");
    fs::create_dir(&failed).unwrap();
    assert!(validate_request(&req).is_err());
    fs::rename(&target, &req.backup).unwrap();
    assert!(superlink_update::recover_interrupted(&req).is_err());
    fs::remove_dir(failed).unwrap();
    req.version = "0.2.1".into();
    assert!(superlink_update::recover_interrupted(&req).is_err());
    assert!(!target.exists() && req.backup.is_dir());
    req.version = "0.2.0".into();
    let result = superlink_update::recover_interrupted(&req)
        .unwrap()
        .unwrap();
    assert!(!result.success && result.rolled_back);
    assert_eq!(
        superlink_update::read_package(&target).unwrap().version,
        "0.1.0"
    );
    assert!(
        superlink_update::recover_interrupted(&req)
            .unwrap()
            .is_none()
    );
}

#[test]
fn rollback_refuses_to_replace_a_busy_workspace() {
    let temp = TempDir::new();
    let target = package_path(&temp);
    create_package(&target, "0.1.0", platform());
    let stage = staged(&temp, &target, "abc", "0.2.0");
    let state = temp.join("data/state.db");
    let backup = temp.join("updates/pre.db");
    common::write_file(&state, b"old");
    let req = request(&target, stage, "abc", "0.2.0").with_state(&state, &backup);
    let report = superlink_update::apply_staged_guarded(
        &req,
        |_| {
            common::write_file(&state, b"active");
            Err(UpdateError::Request("failed launch".into()))
        },
        || Err::<(), _>(UpdateError::Request("busy".into())),
    );
    assert!(!report.success && !report.rolled_back);
    assert_eq!(fs::read(state).unwrap(), b"active");
    assert_eq!(fs::read(backup).unwrap(), b"old");
    assert!(target.exists() && req.backup.exists());
}
