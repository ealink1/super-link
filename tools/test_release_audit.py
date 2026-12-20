"""Offline regression tests. No remote release operation is executed."""
from contextlib import redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import ga_signing
import ga_soak
import publish_release as publish
from release_integrity import SUMS, check_inventory, check_staging
from verify_release import write_checksums


class LocalAudit(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.dist = self.root / 'dist'
        self.dist.mkdir()
        for name in ('App.zip', 'driver.exe'):
            (self.dist / name).write_bytes(b'example')
        write_checksums(self.dist)
        self.frozen = check_inventory(self.dist)

    def test_stale_checksums_and_unexpected_directories(self):
        (self.dist / 'App.zip').write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'checksums differ'):
            check_inventory(self.dist)
        (self.dist / 'extra').mkdir()
        with self.assertRaisesRegex(ValueError, 'unexpected'):
            write_checksums(self.dist)

    def test_modified_file_after_audit_is_rejected_even_with_new_sums(self):
        names = {'App.zip', SUMS}
        stage = publish.stage(self.dist, publish.APP_REPO, names, self.root)[0].parent
        check_staging(stage, names, self.frozen)
        (stage / 'App.zip').write_bytes(b'replaced')
        write_checksums(stage)
        with self.assertRaisesRegex(ValueError, 'changed'):
            check_staging(stage, names, self.frozen)

    def test_audit_mode_can_never_reach_github(self):
        # Exercise the real split and final comparison, with upstream approval
        # checks simulated. The actual GA CLI must always stop before mutation.
        source = 'a' * 40
        plan = {publish.APP_REPO: {'App.zip', SUMS}, publish.DRIVER_REPO: {'driver.exe', SUMS}}
        argv = ['publish_release.py', '--audit-only', '--tag', 'v1.0.0', '--version', '1.0.0',
                '--source', source, '--dist', str(self.dist)]
        with (patch('sys.argv', argv), patch.object(publish, 'gh') as gh,
              patch.object(publish, 'classify', return_value=plan),
              patch.object(publish, 'check_build'), patch.object(publish, 'identity'),
              patch.object(publish, 'require_native_checks') as native,
              patch.object(publish, 'require_soak') as soak,
              patch.object(publish.subprocess, 'run') as verifier, redirect_stdout(StringIO())):
            publish.main()
            gh.assert_not_called()
            native.assert_called_once()
            soak.assert_called_once()
            self.assertIn('verify-manifest', verifier.call_args.args[0])

    def test_matrix_is_bound_to_runner_not_just_a_set_of_labels(self):
        text = (Path(__file__).resolve().parents[1] / '.github/workflows/release.yml').read_text()
        publish.check_workflow_matrix(text)
        swapped = text.replace('windows-2025', 'dummy').replace('windows-11-arm', 'windows-2025')
        with self.assertRaises(ValueError):
            publish.check_workflow_matrix(swapped.replace('dummy', 'windows-11-arm'))

    def test_missing_native_receipt_cannot_bind_to_soak(self):
        ga_soak.candidate(self.dist, '1.0.0').write_bytes(b'zip')
        with self.assertRaisesRegex(ValueError, 'qualification'):
            ga_soak.identity(self.dist, '1.0.0', 'a'*40, self.root)

    def test_live_and_stale_logs_are_not_completed_runs(self):
        path = self.root / 'progress'
        header = dict(pid=1, desktop_pid=2, candidate={}, seconds=ga_soak.SECONDS, start=1000)
        path.write_text(json.dumps(header)+'\n')
        for now, status in [(1050, 'running'), (1100, 'stale')]:
            with patch('ga_soak.time.time', return_value=now):
                self.assertEqual(ga_soak.inspect_soak(path, {})['status'], status)
                with self.assertRaisesRegex(ValueError, 'incomplete'):
                    ga_soak.require_soak(path, {})


class NativeRunner(unittest.TestCase):
    def test_translated_mac_and_wrong_windows_hardware_fail(self):
        with patch('ga_signing.sys.platform', 'darwin'), patch('ga_signing.platform.machine', return_value='x86_64'), \
                patch('ga_signing.probe', return_value='1'):
            with self.assertRaisesRegex(ValueError, 'Rosetta'):
                ga_signing.require_runner('darwin', 'amd64')
        with patch('ga_signing.sys.platform', 'win32'), patch('ga_signing.platform.machine', return_value='AMD64'), \
                patch('ga_signing.windows_cpu', return_value='arm64'):
            with self.assertRaisesRegex(ValueError, 'hardware'):
                ga_signing.require_runner('windows', 'amd64')

    def test_persistent_windows_runner_is_rejected_before_build(self):
        env = dict(GITHUB_ACTIONS='true', RUNNER_ARCH='X64', SUPERLINK_HOSTED_RUNNER='self-hosted')
        with patch.dict(os.environ, env), patch('ga_signing.sys.platform', 'win32'), \
                patch('ga_signing.platform.machine', return_value='AMD64'), \
                patch('ga_signing.windows_cpu', return_value='amd64'):
            with self.assertRaisesRegex(ValueError, 'disposable'):
                ga_signing.require_runner('windows', 'amd64')


class RemoteAudit(unittest.TestCase):
    def setUp(self):
        self.info = dict(id=9, tag_name='v1.0.0', target_commitish='a'*40,
                         draft=True, prerelease=False, name='SuperLink', body='text', html_url='fixture')

    def test_stale_target_is_rejected_before_deleting_a_draft_asset(self):
        with patch.object(publish, 'find_release', return_value=self.info), patch.object(publish, 'gh') as gh:
            with self.assertRaisesRegex(ValueError, 'target'):
                publish.create_draft(publish.APP_REPO, 'v1.0.0', 'b'*40, [], None, '', {})
            gh.assert_not_called()

    def test_already_public_application_is_never_edited(self):
        self.info['draft'] = False
        with patch.object(publish, 'find_release', return_value=self.info), patch.object(publish, 'gh') as gh:
            with self.assertRaisesRegex(ValueError, 'already published'):
                publish.create_draft(publish.APP_REPO, 'v1.0.0', 'a'*40, [], None, '', {}, resume=True)
            gh.assert_not_called()

    def test_partial_release_retry_only_accepts_identical_drivers(self):
        self.info['draft'] = False
        with patch.object(publish, 'find_release', return_value=self.info), patch.object(publish, 'gh') as gh, \
                patch.object(publish, 'verify_remote', side_effect=ValueError('different driver')):
            with self.assertRaisesRegex(ValueError, 'different driver'):
                publish.create_draft(publish.DRIVER_REPO, 'v1.0.0', 'a'*40, [], None, '', {}, resume=True)
            gh.assert_not_called()

    def test_asset_change_between_upload_and_publication_blocks_edit(self):
        with patch.object(publish, 'gh', return_value=json.dumps(self.info)) as gh, \
                patch.object(publish, 'check_tag'), patch.object(publish, 'uploaded_assets', return_value={'a': 2}):
            with self.assertRaisesRegex(ValueError, 'changed'):
                publish.publish_draft(publish.APP_REPO, 'v1.0.0', self.info, {'a': 1})
            self.assertTrue(all(c.args[0] == 'api' for c in gh.call_args_list))

    def test_after_publication_assets_are_rechecked(self):
        with patch.object(publish, 'gh') as gh, patch.object(publish, 'verify_remote') as remote, \
                redirect_stdout(StringIO()):
            publish.publish_draft(publish.DRIVER_REPO, 'v1.0.0', self.info, {})
            gh.assert_called_once()
            self.assertEqual([call.args[-1] for call in remote.call_args_list], [True, False])


if __name__ == '__main__':
    unittest.main()
