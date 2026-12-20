"""Isolated development driver preparation, without starting the desktop."""
import json
import os
from pathlib import Path
import tempfile
import threading
import unittest
from unittest.mock import patch

import dev_run
from database_acceptance import fixture_env


class DevelopmentDrivers(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.agent = root / 'superlink-driver-agent'
        self.agent.write_bytes(b'new')
        self.drivers = root / 'drivers'
        self.drivers.mkdir()
        self.sqlite = self.drivers / 'sqlite-driver-agent'
        self.manifest = self.drivers / 'bundle.json'
        self.manifest.write_bytes(b'previous')
        targets = patch.object(dev_run, 'platform_drivers', return_value=['sqlite', 'mysql'])
        targets.start()
        self.addCleanup(targets.stop)

    def test_seven_agents_have_separate_identity_and_checksum(self):
        core = self.agent.with_name('superlink-sql-agent')
        core.write_bytes(b'sql')
        service = self.agent.with_name('superlink-service-agent')
        service.write_bytes(b'service')
        kinds = ['sqlite', 'mysql', 'postgres', 'mariadb', 'redis', 'duckdb', 'oracle',
                 'oceanbase', 'sqlserver', 'dameng', 'custom']
        sources = {'custom': self.agent, 'redis': service}
        for name in ('duckdb', 'oracle', 'sqlserver', 'extended'):
            path = self.agent.with_name(f'superlink-{name}-agent')
            path.write_bytes(name.encode())
            sources['dameng' if name == 'extended' else name] = path
        sources['oceanbase'] = sources['oracle']

        def probe(path, kind, checksum):
            expected = sources.get(kind, core)
            self.assertEqual(path.read_bytes(), expected.read_bytes())
            self.assertEqual(checksum, dev_run.digest(expected))
            return dict(type=kind, sha256=checksum)

        with patch.object(dev_run, 'platform_drivers', return_value=kinds), \
                patch.object(dev_run, 'probe_driver', side_effect=probe):
            dev_run.prepare_drivers(self.agent, self.drivers, core, service)
        records = json.loads(self.manifest.read_bytes())['drivers']
        self.assertEqual(len({r['sha256'] for r in records}), 7)

    def test_failed_probe_keeps_previous_bundle(self):
        self.sqlite.write_bytes(b'old')
        with patch.object(dev_run, 'probe_driver', side_effect=RuntimeError('bad driver')):
            with self.assertRaisesRegex(RuntimeError, 'bad driver'):
                dev_run.prepare_drivers(self.agent, self.drivers)
        self.assertEqual(self.sqlite.read_bytes(), b'old')
        self.assertEqual(self.manifest.read_bytes(), b'previous')
        self.assertEqual(set(self.drivers.iterdir()), {self.sqlite, self.manifest})

    def test_retail_fixture_does_not_inherit_installed_workspace(self):
        fixture = self.drivers.parent / 'source.db'
        with patch.dict(os.environ, dict(SUPERLINK_TEST_PG='1', SUPERLINK_DATA_ROOT='other',
                                         SUPERLINK_DRIVERS_DIR='other'), clear=True):
            env = fixture_env(fixture)
            self.assertNotIn('SUPERLINK_TEST_PG', env)
            self.assertEqual(Path(env['SUPERLINK_DRIVERS_DIR']), dev_run.ROOT / 'bin/drivers')
            self.assertEqual(Path(env['SUPERLINK_DATA_ROOT']), fixture.resolve().parent / 'workspace')

    def test_reuse_current_links_but_still_probe_in_manifest_order(self):
        os.link(self.agent, self.sqlite)
        def probe(path, kind, checksum):
            self.assertEqual(path.read_bytes(), b'new')
            if kind == 'sqlite':
                self.assertEqual(path, self.sqlite)
            return dict(type=kind, sha256=checksum)
        with patch.object(dev_run, 'probe_driver', side_effect=probe) as probes:
            dev_run.prepare_drivers(self.agent, self.drivers)
        self.assertEqual(probes.call_count, 2)
        records = json.loads(self.manifest.read_bytes())['drivers']
        self.assertEqual([item['type'] for item in records], ['sqlite', 'mysql'])
        self.assertTrue(all(item['sha256'] == dev_run.digest(self.agent) for item in records))

    def test_shared_binary_is_probed_in_order_on_one_worker(self):
        probes = []

        def probe(path, kind, checksum):
            probes.append((kind, threading.get_ident()))
            return dict(type=kind, sha256=checksum)

        with patch.object(dev_run, 'probe_driver', side_effect=probe):
            dev_run.prepare_drivers(self.agent, self.drivers)
        self.assertEqual([kind for kind, _ in probes], ['sqlite', 'mysql'])
        self.assertEqual(len({worker for _, worker in probes}), 1)

    def test_copy_fallback_and_invalid_metadata(self):
        with patch('dev_run.os.link', side_effect=OSError), patch('dev_run.subprocess.run') as run:
            run.return_value.stdout = '{"data": {"driverType": "wrong"}}'
            with self.assertRaisesRegex(RuntimeError, 'mismatch'):
                dev_run.prepare_drivers(self.agent, self.drivers)
        self.assertEqual(list(self.drivers.iterdir()), [self.manifest])


if __name__ == '__main__':
    unittest.main()
