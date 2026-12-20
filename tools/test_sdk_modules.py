"""Offline contract tests for SDK ownership and disposable Windows fixtures."""
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import Mock, patch

import windows_mysql_network as win
from release_platforms import DRIVERS, agent_build_args, agent_package


class Packages(unittest.TestCase):
    def test_restart_manager_only_for_bundled_windows_duckdb(self):
        script = Path(__file__).resolve().parents[1] / 'rust/apps/driver-agent/build.rs'
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / ('build.exe' if os.name == 'nt' else 'build')
            subprocess.run(['rustc', '--edition=2024', script, '-o', exe], check=True)
            for package in set(map(agent_package, DRIVERS)):
                for system, arch in [('windows', 'x86_64'), ('windows', 'aarch64'),
                                     ('macos', 'x86_64'), ('linux', 'x86_64')]:
                    env = dict(os.environ, CARGO_PKG_NAME=package, CARGO_CFG_TARGET_OS=system,
                               CARGO_CFG_TARGET_ARCH=arch)
                    flags = subprocess.check_output([exe], env=env, text=True).splitlines()
                    expected = (system == 'windows' and arch == 'x86_64' and
                                package in ('superlink-driver-agent', 'superlink-duckdb-agent'))
                    self.assertEqual(flags.count('cargo:rustc-link-lib=dylib=rstrtmgr'),
                                     int(expected), (package, system, arch))

    def test_sdk_dependencies_stay_in_their_packages(self):
        apps = Path(__file__).resolve().parents[1] / 'rust/apps'
        owners = {'oracledb': 'oracle', 'tiberius': 'sqlserver', 'duckdb': 'duckdb',
                  'dameng': 'extended', 'iotdb-client-rs': 'extended', 'opengauss': 'extended',
                  'redis': 'service', 'mongodb': 'service', 'pulsar': 'service'}
        names = set(map(agent_package, DRIVERS))
        self.assertEqual(len(names), 7)
        self.assertEqual(set(agent_build_args(DRIVERS)[1::2]), names)
        for package in names:
            folder = apps / package.removeprefix('superlink-')
            manifest = tomllib.loads((folder / 'Cargo.toml').read_text())
            self.assertEqual(manifest['package']['name'], package)
            deps = set(manifest['dependencies'])
            for target in manifest.get('target', {}).values():
                deps.update(target['dependencies'])
            expected = {sdk for sdk, owner in owners.items()
                        if package == f'superlink-{owner}-agent'
                        or (package == 'superlink-driver-agent' and owner != 'service')}
            self.assertEqual(deps.intersection(owners), expected, package)


class WindowsFixture(unittest.TestCase):
    def test_mysql_only_opens_tcp_after_private_bootstrap(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            proc = Mock()
            proc.poll.side_effect = [None, 0, None, 0]
            proc.wait.return_value = 0
            with patch.object(win.subprocess, 'Popen', return_value=proc) as start, \
                    patch.object(win.subprocess, 'run', return_value=Mock(returncode=0)) as run, \
                    patch.object(win, 'matrix') as matrix, patch.object(win, 'stage'):
                win.run(folder, folder)
            bootstrap, server = [c.args[0] for c in start.call_args_list]
            self.assertIn('--skip-networking', bootstrap)
            self.assertIn('--bind-address=127.0.0.1', server)
            self.assertIn('--no-defaults', server)
            self.assertIn('--named-pipe', bootstrap)
            for options in (bootstrap, server):
                self.assertIn('--no-monitor', options)
            shutdowns = [c for c in run.call_args_list if c.kwargs.get('input') == 'SHUTDOWN;']
            self.assertEqual(len(shutdowns), 2)
            for call in shutdowns:
                self.assertIn('--protocol=PIPE', call.args[0])
                self.assertIn(f'--server-public-key-path={folder / "cluster/public_key.pem"}',
                              call.args[0])
                self.assertNotIn(call.kwargs['env']['MYSQL_PWD'], str(call.args))
            self.assertEqual(matrix.call_count, 1)
            password = matrix.call_args.args[0]['SUPERLINK_TEST_MYSQL_PASSWORD']
            for call in start.call_args_list + run.call_args_list:
                self.assertNotIn(password, str(call.args))
            self.assertTrue(any(password in c.kwargs.get('input', '') for c in run.call_args_list))

    def test_no_tcp_listener_after_failed_bootstrap(self):
        with tempfile.TemporaryDirectory() as tmp:
            proc = Mock()
            proc.poll.return_value = None
            with patch.object(win.subprocess, 'Popen', return_value=proc) as start, \
                    patch.object(win.subprocess, 'run', side_effect=[
                        Mock(), Mock(returncode=0), subprocess.CalledProcessError(1, 'mysql')]), \
                    self.assertRaises(subprocess.CalledProcessError):
                win.run(Path(tmp), Path(tmp))
            start.assert_called_once()
            proc.terminate.assert_called_once()
            proc.wait.assert_called_once()
