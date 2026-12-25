"""Qualify a local installation. Never point an updater at an installed user copy."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess as sp
import sys
import tempfile
import time
import zipfile

import psutil

from freeze_trust import BASELINE, baseline_archive, baseline_setup, evidence, rehearsal_inputs, verify_native
from ga_signing import require_runner
from rc_acceptance import seed, check_state
from release_platforms import digest, version_text
from verify_release import verify_installer, verify_zip

MAC = sys.platform == 'darwin'
APP = 'SuperLink.app' if MAC else 'SuperLink'
EXE = Path('Contents/MacOS/superlink' if MAC else 'superlink.exe')
MARKER = Path('Contents/Resources/superlink.package.json' if MAC else 'superlink.package.json')
HELPER = EXE.with_name('update-helper' if MAC else 'update-helper.exe')
UNINSTALL = r'Software\Microsoft\Windows\CurrentVersion\Uninstall\{D7106E93-B1AC-4CDF-B73C-A2506E7B37D1}_is1'


def windows_registration(target, expected):
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL) as handle:
        assert Path(winreg.QueryValueEx(handle, 'InstallLocation')[0]).resolve() == target.resolve()
        assert winreg.QueryValueEx(handle, 'DisplayVersion')[0] == expected


def run(*args, timeout=120):
    return sp.run(args, timeout=timeout, capture_output=True, check=True)


def require_desktop():
    if MAC:
        registry = plistlib.loads(run('ioreg', '-a', '-n', 'Root', '-d1', timeout=10).stdout)
        roots = registry if isinstance(registry, list) else [registry]
        users = [u for root in roots for u in root.get('IOConsoleUsers', [])]
        if not users or all(user.get('CGSSessionScreenIsLocked') for user in users):
            raise RuntimeError('first-frame check requires an unlocked macOS desktop')


def extract(archive, dest):
    if MAC:
        run('ditto', '-x', '-k', archive, dest)
    else:
        with zipfile.ZipFile(archive) as items:
            items.extractall(dest)
    return dest / APP


def uninstall_file(path):
    return not MAC and re.fullmatch(r'unins[0-9]{3}\.(exe|dat|msg)', path.name)


def compare(installed, staged):
    for path in installed.rglob('*'):
        relative = path.relative_to(installed)
        if path.is_symlink():
            raise ValueError(f'unexpected installation link at {relative}')
        if path.parent == installed and uninstall_file(path):
            continue
        if path.is_file() and not (staged / relative).is_file():
            raise ValueError(f'unexpected installed file at {relative}')
    for src in staged.rglob('*'):
        if src.is_file():
            path = installed / src.relative_to(staged)
            if path.is_symlink() or not path.is_file() or digest(path) != digest(src):
                raise ValueError(f'installer and updater differ at {src.relative_to(staged)}')


@contextmanager
def install(base, installer):
    target = base / '临时安装 副本' / APP
    target.parent.mkdir(parents=True)
    if MAC:
        mount = base / 'volume'
        mount.mkdir()
        run('hdiutil', 'verify', installer)
        run('hdiutil', 'attach', '-readonly', '-nobrowse', '-mountpoint', mount, installer)
        try:
            shutil.copytree(mount / APP, target)
        finally:
            run('diskutil', 'eject', mount)
        run('codesign', '--verify', '--deep', '--strict', target)
        yield target
        return

    # Inno Setup writes HKCU even with an explicit /DIR. Never run it on
    # developer machines or on persistent, self-hosted runners.
    if os.getenv('GITHUB_ACTIONS') != 'true' or os.getenv('SUPERLINK_HOSTED_RUNNER') != 'github-hosted':
        raise RuntimeError('Windows installer checks require a disposable hosted runner')
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL):
            raise RuntimeError('existing installation detected')
    except FileNotFoundError:
        pass
    flags = ['/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART']
    run(installer, *flags, '/NOICONS', '/NOCLOSEAPPLICATIONS', f'/DIR={target}')
    uninstaller = target / 'unins000.exe'
    try:
        windows_registration(target, json.loads((target / MARKER).read_bytes())['version'])
        assert uninstaller.is_file()
        yield target
        assert uninstaller.is_file(), 'upgrade lost the uninstaller'
    finally:
        if uninstaller.is_file():
            run(uninstaller, *flags)
            assert not any((target / p).exists() for p in (EXE, HELPER, MARKER)), 'incomplete uninstall'
            try:
                with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL):
                    raise RuntimeError('uninstall left a registered application')
            except FileNotFoundError:
                pass


@contextmanager
def running_app(app, root, version):
    require_desktop()
    health = root / 'updates/launch.json'
    health.unlink(missing_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    env['SUPERLINK_DATA_ROOT'] = str(root)
    child = sp.Popen([app / EXE, '--data-root', root, '--health-file', health,
                      '--health-token', 'freeze'], env=env, cwd=app,
                     stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    try:
        deadline = time.monotonic() + 60
        while child.poll() is None and time.monotonic() < deadline:
            if health.is_file():
                assert json.loads(health.read_bytes()) == dict(pid=child.pid, token='freeze', version=version)
                yield child
                return
            time.sleep(0.1)
        require_desktop()
        raise RuntimeError('native startup confirmation failed')
    finally:
        if child.poll() is None:
            child.kill()
        child.wait(timeout=15)


def launch(app, root, version):
    with running_app(app, root, version):
        pass


def exercise(base, installed, candidate, version, prior=None):
    root = base / '隔离 工作区'
    updates = root / 'updates'
    updates.mkdir(parents=True)
    state = root / 'state.db'
    seed(state)
    if prior:
        compare(installed, prior)
        previous = json.loads((prior / MARKER).read_bytes())['version']
        launch(installed, root, previous)
    else:
        launch(installed, root, version)
        # In CI the tag need not have a predecessor. Use a previous-version
        # marker only for the isolated replacement test, after real startup.
        previous = '0.1.0'
        marker = json.loads((installed / MARKER).read_bytes())
        marker['version'] = previous
        (installed / MARKER).write_text(json.dumps(marker))
    check_state(state, 2)
    original = digest(installed / EXE)
    helper = base / HELPER.name
    shutil.copy2(candidate / HELPER, helper)
    for fail in (True, False):
        token = 'rollback' if fail else 'upgrade'
        stage = installed.with_name('.superlink-stage-' + token)
        backup = installed.with_name(APP + '.backup-' + token)
        shutil.copytree(candidate, stage)
        if fail:
            (stage / EXE).write_bytes(b'invalid disposable launch fixture')
        parent = sp.Popen([sys.executable, '-c', 'pass'])
        parent.wait(timeout=10)
        req = updates / 'request.json'
        req.write_text(json.dumps(dict(target=str(installed), stage=str(stage), backup=str(backup),
                                       token=token, version=version)))
        report = updates / 'last-update.json'
        report.unlink(missing_ok=True)
        try:
            env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
            env['SUPERLINK_DATA_ROOT'] = str(root)
            result = sp.run([helper, req, str(parent.pid), root], timeout=100, cwd=base, env=env,
                            stdout=sp.DEVNULL, stderr=sp.DEVNULL)
            outcome = json.loads(report.read_bytes())
            assert result.returncode == int(fail) and outcome['success'] == (not fail), outcome['message']
            assert outcome['rolledBack'] == fail and outcome['version'] == version
        finally:
            for proc in psutil.process_iter(['exe']):
                if proc.info['exe'] and Path(proc.info['exe']) == installed / EXE:
                    proc.kill()
                    proc.wait(timeout=15)
        if fail:
            assert digest(installed / EXE) == original
            if prior:
                compare(installed, prior)
        else:
            # After the health handshake the helper removes the old bundle.
            assert not backup.exists(), 'successful upgrade left the old application backup'
            compare(installed, candidate)
        if not MAC:
            assert (installed / 'unins000.exe').is_file() and (installed / 'unins000.dat').is_file()
            windows_registration(installed, previous if fail and prior else version)
        if prior or not fail:
            launch(installed, root, previous if fail else version)
        check_state(updates / f'state-{token}.db', 2)
        check_state(state, 2)
        print(token, 'verified', flush=True)


def qualify(dist, version, arch, prior=None, official=False, source=None, rehearsal=False):
    if official and rehearsal:
        raise ValueError('unsigned rehearsal cannot qualify for GA')
    require_desktop()
    system = 'darwin' if MAC else 'windows'
    if official or rehearsal:
        (dist / f'qualified-{system}-{arch}.json').unlink(missing_ok=True)
        require_runner(system, arch)
    archive = dist / f'SuperLink_{version}_{system}_{arch}.zip'
    installer = dist / (f'SuperLink-{version}-macos-{arch}.dmg' if MAC else
                        f'SuperLink-{version}-windows-{arch}-setup.exe')
    verify_installer(dist, version, system, arch)
    verify_zip(archive, version, system, arch)
    with tempfile.TemporaryDirectory(prefix='superlink-freeze-') as tmp:
        base = Path(tmp).resolve()
        candidate = extract(archive, base / 'zip')
        old_setup = None
        if official:
            agents = list(dist.glob(f'*-agent_{version}_{system}_{arch}*'))
            signing = verify_native(candidate, installer, system, agents)
            old = baseline_archive(base, version, system, arch)
            verify_zip(old, BASELINE, system, arch)
            prior = extract(old, base / 'baseline')
        elif rehearsal:
            previous, old, old_setup = rehearsal_inputs(base, version, system, arch)
            verify_zip(old, previous, system, arch)
            prior = extract(old, base / 'baseline')
        with install(base, installer) as installed:
            compare(installed, candidate)
            if prior:
                fresh = base / 'fresh'
                (fresh / 'updates').mkdir(parents=True)
                seed(fresh / 'state.db')
                launch(installed, fresh, version)
                check_state(fresh / 'state.db', 2)
            else:
                exercise(base, installed, candidate, version)
        if prior:
            # The old application must open its own workspace first. On
            # Windows use the original registration and uninstall database.
            if MAC:
                installed = base / 'upgrade' / APP
                shutil.copytree(prior, installed)
                exercise(base, installed, candidate, version, prior)
            else:
                with install(base / 'upgrade', old_setup or baseline_setup(base, arch)) as installed:
                    exercise(base, installed, candidate, version, prior)
    if official:
        result = evidence(dist, version, system, arch, source)
        result['signing'] = signing
        (dist / f'qualified-{system}-{arch}.json').write_text(json.dumps(result))
    print('native package checks passed', system, arch, version, flush=True)


if __name__ == '__main__':
    if not __debug__ or sys.platform not in ('darwin', 'win32'):
        raise SystemExit('requires macOS or Windows and enabled assertions')
    parser = argparse.ArgumentParser()
    parser.add_argument('--version', required=True)
    parser.add_argument('--arch', required=True, choices=('arm64', 'amd64'))
    parser.add_argument('--dist', type=Path, default=Path('dist'))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--official', action='store_true')
    mode.add_argument('--rehearsal', action='store_true', help='real predecessor, no GA qualification')
    parser.add_argument('--source')
    args = parser.parse_args()
    qualify(args.dist.resolve(), version_text(args.version), args.arch,
            official=args.official, source=args.source, rehearsal=args.rehearsal)
