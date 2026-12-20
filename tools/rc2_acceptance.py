"""Offline macOS RC2 acceptance. Use built debug artifacts and local Git tags."""
import argparse
from contextlib import closing, contextmanager
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

from rc_acceptance import (APP, ARCH, DEBUG, HELPER, MARKER, ROOT, VERSION,
                           check_state, package, restart, seed, upgrade)


@contextmanager
def limited_volume(base):
    """Never intentionally fill the host filesystem, even if attachment fails."""
    image, mount = base / 'fault.dmg', base / 'volume'
    mount.mkdir()
    sp.run(['hdiutil', 'create', '-size', '32m', '-fs', 'HFS+',
            '-volname', 'SuperLinkRC2', image], check=True, timeout=60)
    sp.run(['hdiutil', 'attach', '-nobrowse', '-mountpoint', mount, image],
           check=True, timeout=60)
    try:
        usage = shutil.disk_usage(mount)
        if not mount.is_mount() or usage.total > 64 << 20 or usage.free < 8 << 20:
            raise RuntimeError('expected a disposable small disk image')
        with (mount / 'padding').open('xb') as out:
            for _ in range((usage.free >> 20) - 1):
                out.write(b'P' * (1 << 20))
            out.flush()
            os.fsync(out.fileno())
        assert shutil.disk_usage(mount).free < 3 << 20
        yield mount
    finally:
        sp.run(['diskutil', 'eject', mount], check=True, timeout=60)


def fixture(folder, backup_dir, helper):
    root = folder / 'data'
    updates = root / 'updates'
    updates.mkdir(parents=True)
    state = root / 'state.sqlite'
    seed(state)
    with closing(sqlite3.connect(state)) as db:
        db.executescript('CREATE TABLE padding(data BLOB); INSERT INTO padding VALUES(zeroblob(6291456));')
    target = folder / 'SuperLink.app'
    stage = folder / '.superlink-stage-rc'
    backup = folder / 'SuperLink.app.backup-rc'
    for bundle, version in ((target, '0.1.0'), (stage, VERSION)):
        marker = dict(id='io.github.ealink1.superlink', version=version, os='darwin',
                      arch=ARCH, executable=str(APP), helper=str(HELPER))
        (bundle / MARKER).parent.mkdir(parents=True)
        (bundle / MARKER).write_text(json.dumps(marker))
        (bundle / APP).parent.mkdir(parents=True)
        (bundle / APP).write_text('#!/bin/sh\nexit 23\n')
        (bundle / APP).chmod(0o700)
        (bundle / HELPER).touch()
    parent = sp.Popen([sys.executable, '-c', 'pass'])
    parent.wait(timeout=10)
    report = updates / 'last-update.json'
    req = updates / 'request.json'
    data = dict(target=str(target), stage=str(stage), backup=str(backup), parentPid=parent.pid,
                version=VERSION, token='rc', dataRoot=str(root), report=str(report),
                healthFile=str(updates / 'health-rc.json'), stateBackup=str(backup_dir / 'state.db'))

    req.write_text(json.dumps(data))

    def invoke():
        req.write_text(json.dumps(data))
        report.unlink(missing_ok=True)
        result = sp.run([helper, '--request', req], timeout=30,
                        capture_output=True)
        assert result.returncode == 1, 'unexpected helper exit'
        outcome = json.loads(report.read_text())
        assert not outcome['success']
        assert json.loads((target / MARKER).read_text())['version'] == '0.1.0'
        assert not backup.exists()
        check_state(state, 1)
        return outcome
    return invoke, target, stage, backup


def storage_fault(folder, destination, reason, helper):
    run, _, stage, _ = fixture(folder, destination, helper)
    outcome = run()
    assert not outcome['rolledBack'] and stage.exists()
    assert 'local state backup failed' in outcome['message'] and reason in outcome['message'], outcome['message']
    assert not (destination / 'state.db').exists() and not list(destination.glob('.state-*'))
    if reason == 'os error 28':
        (destination / 'padding').unlink()
    else:
        destination.chmod(0o700)
    assert run()['rolledBack'], 'same request must be retryable after fixing storage'
    check_state(destination / 'state.db', 1)
    print('backup failure, clean retry and failed-launch rollback passed', reason, flush=True)


def kill_during_handshake(folder, helper):
    """Kill only our temporary helper once the new bundle is running."""
    _, target, stage, backup = fixture(folder, folder, helper)
    data = folder / 'data'
    updates = data / 'updates'
    request = updates / 'request.json'
    (stage / APP).write_text(f'#!{sys.executable}\n' + """
from pathlib import Path
import os, time
root = Path(os.environ['SUPERLINK_DATA_ROOT'])
(root / 'launched').touch()
for _ in range(500):
    if (root / 'stop').is_file():
        break
    time.sleep(0.02)
(root / 'exited').touch()
""")
    def wait_for(name):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            if (data / name).exists():
                return
            time.sleep(0.02)
        raise TimeoutError(name)

    args = [helper, '--request', request]
    child = sp.Popen(args, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    try:
        wait_for('launched')
        assert child.poll() is None
        child.kill()
        child.wait(timeout=10)
    finally:
        (data / 'stop').touch()
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)
    wait_for('exited')
    assert request.exists() and not (updates / 'last-update.json').exists()
    # The helper cannot infer whether the user has changed the new workspace.
    # Replaying a stale request must never overwrite either copy.
    assert sp.run(args, capture_output=True, timeout=15).returncode == 1
    assert json.loads((target / MARKER).read_text())['version'] == VERSION
    assert json.loads((backup / MARKER).read_text())['version'] == '0.1.0'
    check_state(data / 'state.sqlite', 1)
    check_state(folder / 'state.db', 1)
    print('forced helper exit preserved both bundles and workspace copies', flush=True)


def faults(base, helper):
    kill_during_handshake(base / 'killed', helper)
    denied = base / 'denied'
    denied.mkdir(mode=0o500)
    try:
        storage_fault(base / 'permission', denied, 'os error 13', helper)
    finally:
        denied.chmod(0o700)
    with limited_volume(base) as mount:
        storage_fault(base / 'full', mount, 'os error 28', helper)
    for rollback in (False, True):
        run, target, stage, backup = fixture(base / f'gap-{rollback}', base, helper)
        target.rename(backup)
        if rollback:
            stage.rename(stage.with_suffix('.failed'))
        assert run()['rolledBack']
    print('interrupted upgrade and rollback rename gaps recovered', flush=True)


def historical(base, installed):
    for tag in ('v0.1.0', 'v0.1.10', 'v0.1.30', 'v0.2.0', 'v0.2.15'):
        legacy = tag.startswith('v0.1.')
        source = 'internal/infra/state/store.go' if legacy else 'rust/crates/superlink-infra/src/state.rs'
        text = sp.check_output(['git', 'show', f'{tag}:{source}'], cwd=ROOT, text=True, timeout=15)
        schema = re.findall(r'CREATE TABLE (?:profiles|drafts|history|settings|saved_queries)\([^;]*?\);', text)
        assert len(schema) == 5 and 'PRAGMA user_version=2' in text, tag
        root = base / tag
        (root / 'updates').mkdir(parents=True)
        state = root / ('state.sqlite' if legacy else 'state.db')
        with closing(sqlite3.connect(state)) as db:
            db.executescript('\n'.join(schema) + """
                PRAGMA user_version=2;
                INSERT INTO settings VALUES('ui.appearance','dark');
                INSERT INTO profiles VALUES('p','连接','{"id":"p","name":"连接"}','',4);
                INSERT INTO drafts VALUES('d','p','{"id":"d","profileId":"p","text":"SELECT 1"}');
                INSERT INTO history VALUES(7,'p','SELECT 2',1,1,100,100);
                INSERT INTO saved_queries VALUES('s','p','查询','','','SELECT 3',2,100);
            """)
            def snapshot(conn):
                return [conn.execute(f'SELECT * FROM {table}').fetchall()
                        for table in ('profiles', 'drafts', 'history', 'saved_queries')]
            before = snapshot(db)
        restart(installed, root)
        check_state(state, 2)
        with closing(sqlite3.connect(state.as_uri() + '?mode=ro', uri=True)) as db:
            assert snapshot(db) == before, tag
            assert db.execute("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('notebook','shell_hosts')").fetchone() == (2,)
        print('historical schema and records preserved', tag, flush=True)


if __name__ == '__main__':
    if sys.platform != 'darwin' or not ARCH or not __debug__ or os.geteuid() == 0:
        raise SystemExit('Requires a non-root macOS user and Python assertions')
    parser = argparse.ArgumentParser()
    parser.add_argument('--faults-only', type=Path, metavar='HELPER',
                        help='run headless fault checks against the specified helper')
    args = parser.parse_args()
    sp.run([sys.executable, ROOT / 'tools/test_rc_release.py'], check=True, timeout=60)
    with tempfile.TemporaryDirectory(prefix='superlink-rc2-') as temp:
        base = Path(temp).resolve()
        if args.faults_only:
            faults(base, args.faults_only.resolve(strict=True))
            print('SuperLink update fault checks passed')
            sys.exit(0)
        faults(base, DEBUG / 'update-helper')
        installed = package(base)
        upgrade(base, installed, True)
        upgrade(base, installed, False)
        historical(base, installed)
    print('SuperLink macOS RC2 checks passed')
