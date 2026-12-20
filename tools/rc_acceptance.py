"""macOS RC smoke test. Only launch isolated copies from a temporary directory."""
import json
import os
from pathlib import Path
import platform
import shutil
import sqlite3
import subprocess as sp
import sys
import tempfile
import time
import tomllib
from contextlib import closing

from build import package_application, ROOT
from verify_release import verify_artifact_file, verify_installer, verify_zip

DEBUG = ROOT / 'rust/target/debug'
VERSION = tomllib.loads((ROOT / 'rust/Cargo.toml').read_text())['workspace']['package']['version']
ARCH = {'arm64': 'arm64', 'x86_64': 'amd64'}.get(platform.machine())
MARKER = Path('Contents/Resources/superlink.package.json')
APP = Path('Contents/MacOS/superlink')
HELPER = APP.with_name('update-helper')


def package(tmp, *, debug=DEBUG, arch=ARCH):
    binary, dist = tmp / 'bin', tmp / 'dist'
    agents = binary / 'drivers'
    agents.mkdir(parents=True)
    dist.mkdir()
    for name in ['superlink', 'update-helper']:
        shutil.copy2(debug / name, binary / name)
    agent = agents / 'sqlite-driver-agent'
    source = debug / 'superlink-sql-agent'
    shutil.copy2(source if source.is_file() else debug / 'superlink-driver-agent', agent)
    response = sp.run([agent], input=b'{"id":1,"method":"metadata"}\n',
                      capture_output=True, timeout=30, check=True)
    meta = json.loads(response.stdout)['data']
    assert meta['driverType'] == 'sqlite' and meta['implementation'] == 'rust'
    records = [dict(type='sqlite', revision=meta['agentRevision'],
                    protocol=meta['protocolSchema'], source='application-bundle')]
    os.environ.pop('SUPERLINK_MAC_SIGN_IDENTITY', None)
    os.environ.pop('SUPERLINK_MAC_NOTARY_PROFILE', None)
    record = package_application(binary, dist, VERSION, 'darwin', arch, records)
    verify_artifact_file(dist, record, VERSION, 'darwin', arch, set())
    verify_zip(dist / record['filename'], VERSION, 'darwin', arch)
    verify_installer(dist, VERSION, 'darwin', arch)
    mounted = tmp / 'mounted'
    mounted.mkdir()
    sp.run(['hdiutil', 'attach', '-readonly', '-nobrowse', '-mountpoint', mounted,
            next(dist.glob('*.dmg'))], timeout=90, check=True)
    try:
        installed = tmp / '本地安装 副本' / 'SuperLink.app'
        shutil.copytree(mounted / 'SuperLink.app', installed)
        sp.run(['codesign', '--verify', '--deep', '--strict', installed], check=True, timeout=30)
    finally:
        sp.run(['diskutil', 'eject', mounted], check=True, timeout=60)
    print('ZIP, DMG, temporary installation and ad-hoc signature passed', flush=True)
    return installed


def seed(state):
    # A v1 workspace, optional tables absent. Leave the most recent commit in WAL.
    with closing(sqlite3.connect(state)) as db:
        db.executescript("""
            PRAGMA journal_mode=WAL;
            CREATE TABLE profiles(id TEXT PRIMARY KEY,name TEXT,metadata TEXT,secret_ref TEXT,revision INTEGER);
            CREATE TABLE drafts(id TEXT PRIMARY KEY,profile_id TEXT REFERENCES profiles(id),metadata TEXT);
            CREATE TABLE history(id INTEGER PRIMARY KEY,profile_id TEXT REFERENCES profiles(id),
                text TEXT,success INTEGER,rows_count INTEGER,duration_ns INTEGER,created_at INTEGER);
            CREATE TABLE settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
            PRAGMA user_version=1;
        """)
    result = sp.run([sys.executable, '-c', """
import os, sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("INSERT INTO settings VALUES('ui.appearance','dark')")
db.commit()
db.execute("INSERT INTO settings VALUES('pending','uncommitted')")
os._exit(9)
""", state], timeout=15, check=False)
    assert result.returncode == 9
    assert Path(str(state) + '-wal').stat().st_size > 32


def check_state(path, version):
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert not db.execute('PRAGMA foreign_key_check').fetchall()
        assert db.execute('PRAGMA user_version').fetchone()[0] == version
        assert db.execute("SELECT count(*) FROM settings WHERE key='ui.appearance'").fetchone()[0] == 1
        assert db.execute("SELECT count(*) FROM settings WHERE key IN ('pending','failed')").fetchone()[0] == 0


def upgrade(base, installed, fail):
    import psutil
    folder = base / ('旧版回退' if fail else '新版升级')
    root = folder / 'data 工作区'
    updates = root / 'updates'
    updates.mkdir(parents=True)
    state = root / ('state.sqlite' if fail else 'state.db')
    seed(state)
    target = folder / 'SuperLink.app'
    stage = folder / '.superlink-stage-rc'
    shutil.copytree(installed, stage)
    # Only the previous version's marker and entry points are needed for the swap.
    marker = json.loads((stage / MARKER).read_text())
    marker['version'] = '0.1.0'
    (target / MARKER).parent.mkdir(parents=True)
    (target / APP).parent.mkdir(parents=True)
    (target / MARKER).write_text(json.dumps(marker))
    for name in [APP, HELPER]:
        (target / name).write_bytes(b'previous fixture')
    request = updates / 'request.json'
    report = updates / 'last-update.json'
    backup = folder / 'SuperLink.app.backup-rc'
    data = dict(target=str(target), stage=str(stage), backup=str(backup),
                version=VERSION, token='rc')
    # An exited parent avoids waiting for or terminating any installed application.
    parent = sp.Popen([sys.executable, '-c', 'pass'])
    parent.wait(timeout=10)
    if fail:
        data.update(dataRoot=str(root), parentPid=parent.pid, report=str(report),
                    stateBackup=str(updates / 'state-rc.sqlite'),
                    healthFile=str(updates / 'health-rc.json'))
        args = ['--request', request]
        (stage / APP).write_text(f'#!{sys.executable}\n' + """
import os, sqlite3, sys
from pathlib import Path
root = Path(sys.argv[sys.argv.index('--data-root')+1])
db = sqlite3.connect(root / 'state.sqlite')
db.execute("INSERT INTO settings VALUES('failed','discard')")
db.execute('PRAGMA user_version=2')
db.commit()
(root / 'launched').touch()
os._exit(23)
""")
        (stage / APP).chmod(0o700)
    else:
        args = [request, str(parent.pid), root]
    request.write_text(json.dumps(data))
    env = dict(os.environ, SUPERLINK_DATA_ROOT=str(folder / 'fallback'))
    env.pop('SUPERLINK_DRIVERS_DIR', None)
    killed = False
    try:
        result = sp.run([installed / HELPER, *args], env=env, timeout=100, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
        outcome = json.loads(report.read_text())
        assert outcome['success'] == (not fail) and outcome['rolledBack'] == fail
        assert (result.returncode == 0) == (not fail)
        assert not (folder / 'fallback').exists()
        if fail:
            assert (root / 'launched').exists()
            assert (target / APP).read_bytes() == b'previous fixture'
        else:
            assert (backup / APP).read_bytes() == b'previous fixture'
            check_state(updates / 'state-rc.db', 1)
    finally:
        # Simulate abrupt termination only for the unique temporary executable.
        for proc in psutil.process_iter(['exe']):
            if proc.info['exe'] == str(target / APP):
                proc.kill()
                proc.wait(timeout=10)
                killed = True
    if not fail:
        assert killed, 'upgraded process exited unexpectedly'
        restart(target, root)
    check_state(state, 1 if fail else 2)
    print('legacy crash rollback passed' if fail else 'native upgrade and crash recovery passed')


def restart(target, root):
    health = root / 'updates/restart.json'
    env = dict(os.environ, SUPERLINK_DATA_ROOT=str(root))
    env.pop('SUPERLINK_DRIVERS_DIR', None)
    child = sp.Popen([target / APP, '--data-root', root, '--health-file', health,
                      '--health-token', 'restart'], env=env,
                     stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    try:
        until = time.monotonic() + 45
        while time.monotonic() < until and child.poll() is None:
            if health.is_file():
                confirmation = json.loads(health.read_text())
                assert confirmation == dict(token='restart', pid=child.pid, version=VERSION)
                print('workspace lease reacquired after forced exit')
                return
            time.sleep(0.1)
        raise RuntimeError('relaunch after crash failed')
    finally:
        if child.poll() is None:
            child.terminate()
        child.wait(timeout=10)


if __name__ == '__main__':
    if sys.platform != 'darwin' or not ARCH or not __debug__:
        raise SystemExit('Requires macOS and Python assertions')
    with tempfile.TemporaryDirectory(prefix='superlink-rc-') as tmp:
        base = Path(tmp).resolve()
        app = package(base)
        upgrade(base, app, True)
        upgrade(base, app, False)
