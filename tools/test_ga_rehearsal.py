"""No live signing, accounts, installers or Release operations are used."""
from contextlib import redirect_stdout, redirect_stderr
from io import StringIO
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import uuid

import freeze_trust
import ga_receipts
import ga_soak


class Notarization(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        env = patch.dict(os.environ, SUPERLINK_NOTARY_RECEIPTS=str(root / 'proof'),
                         SUPERLINK_MAC_NOTARY_PROFILE='fixture')
        env.start()
        self.addCleanup(env.stop)
        self.app = root / 'SuperLink.app'
        exe = self.app / 'Contents/MacOS/superlink'
        exe.parent.mkdir(parents=True)
        exe.write_bytes(b'app')
        self.installer = root / 'installer.dmg'
        self.installer.write_bytes(b'dmg')
        self.agent = root / 'agent'
        self.agent.write_bytes(b'agent')
        self.ids = {}
        for part, path in [('agent', self.agent), ('app', self.app), ('installer', self.installer)]:
            self.ids[part] = str(uuid.uuid4())
            response = dict(id=self.ids[part], status='Accepted', ignored='not included')
            ga_receipts.record_notary(path, response, part == 'agent')
            stored = json.loads((root / 'proof' / (part + '.json')).read_bytes())
            self.assertEqual(set(stored), {'request', 'sha256'})

    def query(self, *args):
        self.assertEqual(args[:3], ('xcrun', 'notarytool', 'info'))
        return subprocess.CompletedProcess(args, 0, stdout=json.dumps(dict(id=args[3], status='Accepted')))

    def test_sql_and_extended_agents_are_bound_to_their_own_signed_bytes(self):
        root = self.agent.parent
        (root / 'proof' / 'agent.json').unlink()
        folder = root / 'signed'
        folder.mkdir()
        paths = []
        for kind, sdk in [('mysql', 'sql'), ('redis', 'service'), ('duckdb', 'duckdb'),
                          ('oracle', 'oracle'), ('oceanbase', 'oracle'), ('sqlserver', 'sqlserver'),
                          ('custom', 'driver'), ('dameng', 'extended')]:
            (folder / f'superlink-{sdk}-agent').write_bytes(sdk.encode())
            target = root / f'{kind}-agent_version'
            target.write_bytes(sdk.encode())
            paths.append(target)
        ga_receipts.record_notary(folder, dict(id=self.ids['agent'], status='Accepted'), True)
        check = lambda: ga_receipts.apple_submissions(self.app, self.installer, paths, self.query)
        self.assertEqual(check(), self.ids)
        (root / 'oceanbase-agent_version').write_bytes(b'sqlserver')
        with self.assertRaises(ValueError):
            check()

    def test_each_accepted_request_is_rechecked(self):
        ids = ga_receipts.apple_submissions(self.app, self.installer, [self.agent], self.query)
        self.assertEqual(self.ids, ids)
        ga_receipts.validate_signing(dict(publisher='A'*40, notary=ids), 'darwin')

    def test_changed_agent_and_unconfirmed_submission_are_refused(self):
        def denied(*args):
            return subprocess.CompletedProcess(args, 0, stdout='{"status":"Invalid"}')
        with self.assertRaisesRegex(ValueError, 'cannot confirm'):
            ga_receipts.apple_submissions(self.app, self.installer, [self.agent], denied)
        self.agent.write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'changed'):
            ga_receipts.apple_submissions(self.app, self.installer, [self.agent], self.query)

    def test_duplicate_or_incomplete_signing_evidence(self):
        self.ids['app'] = self.ids['installer']
        with self.assertRaisesRegex(ValueError, 'duplicate'):
            ga_receipts.validate_signing(dict(publisher='A'*40, notary=self.ids), 'darwin')
        with self.assertRaisesRegex(ValueError, 'timestamp'):
            ga_receipts.validate_signing(dict(publisher='B'*40, timestamped=False), 'windows')

    def test_mixed_publishers_and_reused_apple_ids_are_refused(self):
        first = dict(publisher='A'*40, notary=self.ids)
        changed = dict(first, publisher='B'*40)
        for second, reason in [(first, 'reused'), (changed, 'inconsistent')]:
            with patch('freeze_trust.check_receipt', side_effect=[first, second]):
                with self.assertRaisesRegex(ValueError, reason):
                    freeze_trust.require_native_checks(Path(), Path(), '1.0.0', 'a'*40)


class Rehearsal(unittest.TestCase):
    def test_real_predecessor_without_relaxing_ga_version_check(self):
        with patch('freeze_trust.download_baseline', side_effect=lambda path, *args: path):
            for system, arch in freeze_trust.RELEASE_PLATFORMS:
                base = Path('fixture')
                version = freeze_trust.BASELINE
                old, archive, installer = freeze_trust.rehearsal_inputs(base, version, system, arch)
                self.assertIn(f'{old}_{system}_{arch}', archive.name)
                self.assertEqual(installer is not None, system == 'windows')
                with self.assertRaisesRegex(ValueError, 'newer'):
                    freeze_trust.baseline_archive(base, version, system, arch)

    def test_saved_archive_digest_is_local_inspection_only(self):
        argv = ['ga_soak.py', '--version', '1.0.0', '--source', 'local', '--log', 'unused',
                '--archive-sha256', 'a'*64]
        with patch('ga_soak.inspect_soak', return_value={'status': 'running'}) as inspect:
            for extra in ([], ['--inspect', '--official']):
                with patch.object(sys, 'argv', argv + extra), redirect_stderr(StringIO()):
                    with self.assertRaises(SystemExit):
                        ga_soak.main()
            inspect.assert_not_called()
            with patch.object(sys, 'argv', argv + ['--inspect']), redirect_stdout(StringIO()):
                ga_soak.main()
            self.assertEqual(inspect.call_args.args[1]['archive'], 'a'*64)

    def test_rehearsal_stops_before_the_write_job(self):
        workflow = (Path(__file__).resolve().parents[1] / '.github/workflows/release.yml').read_text()
        checks, publish = workflow.split('\n  release:\n')
        self.assertNotIn('contents: write', checks)
        self.assertNotIn('SUPERLINK_DRIVER_RELEASE_TOKEN', checks)
        self.assertIn('publish_release.py --audit-only', checks)
        self.assertIn("needs.prepare.outputs.rehearsal == 'none'", publish)
        self.assertIn("needs.audit.result == 'success'", publish)
        self.assertIn('name: audited-metadata', publish)
        self.assertNotIn('sign --assets-dir', publish)


if __name__ == '__main__':
    unittest.main()
