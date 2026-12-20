"""GA admission tests. These fixtures never contact a signing service."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from freeze_trust import notarize, require_newer, baseline_setup, verify_native
from ga_signing import mac_identity, notary_profile, probe, timestamp_service, windows_identity
from ga_soak import require_soak, SECONDS


class Signing(unittest.TestCase):
    def test_match_only_the_configured_developer_id(self):
        cert = 'D' * 40
        name = 'Developer ID Application: Example (TEAM)'
        identities = f'1) {cert} "{name}"\n2) {"E"*40} "Apple Development: Example"'
        with patch('ga_signing.probe', return_value=identities), patch.dict(os.environ, {}, clear=True):
            for invalid in ('-', 'Example', 'E' * 40):
                os.environ['SUPERLINK_MAC_SIGN_IDENTITY'] = invalid
                with self.assertRaises(ValueError):
                    mac_identity()
            for valid in (name, cert.lower()):
                os.environ['SUPERLINK_MAC_SIGN_IDENTITY'] = valid
                self.assertEqual(mac_identity(), cert)

    def test_invalid_notary_access_is_fatal(self):
        with patch.dict(os.environ, {'SUPERLINK_MAC_NOTARY_PROFILE': 'example'}), \
                patch('ga_signing.probe', return_value='{}') as command:
            with self.assertRaises(ValueError):
                notary_profile()
            self.assertIn('history', command.call_args.args)
            self.assertNotIn('submit', command.call_args.args)

    def test_error_messages_do_not_echo_credentials(self):
        error = subprocess.CalledProcessError(1, 'hidden', stderr='sensitive value')
        with patch('ga_signing.subprocess.run', side_effect=error):
            with self.assertRaises(ValueError) as raised:
                probe('security', 'hidden')
            self.assertEqual(str(raised.exception), 'security signing check failed')

    def test_standalone_agent_uses_zip_without_stapling(self):
        env = dict(SUPERLINK_MAC_SIGN_IDENTITY='fixture', SUPERLINK_MAC_NOTARY_PROFILE='fixture')
        with patch.dict(os.environ, env), patch('freeze_trust.checked') as command:
            command.return_value.stdout = '{"status":"Accepted"}'
            notarize(Path('agent'), standalone=True)
            self.assertEqual([c.args[0] for c in command.call_args_list], ['ditto', 'xcrun', 'spctl'])

    def test_windows_trust_requires_the_configured_publisher(self):
        with patch('freeze_trust.checked'), patch('freeze_trust.windows_tool', return_value='signtool'), \
                patch('freeze_trust.check_windows_publisher', side_effect=ValueError('wrong signer')) as verify:
            with self.assertRaisesRegex(ValueError, 'wrong signer'):
                verify_native(Path('app'), Path('setup.exe'), 'windows', [Path('driver.exe')])
            self.assertEqual(len(verify.call_args.args[0]), 5)

    def test_windows_signing_inputs(self):
        with patch.dict(os.environ, {}, clear=True):
            with self.assertRaises(ValueError):
                windows_identity()
            os.environ['SUPERLINK_WINDOWS_CERT_SHA1'] = 'b' * 40
            self.assertEqual(windows_identity(), 'B' * 40)
            for url in ('http://example.org', 'https://', 'https://example.org/?key=test', 'https://u:p@example.org'):
                os.environ['SUPERLINK_WINDOWS_TIMESTAMP_URL'] = url
                with self.assertRaises(ValueError):
                    timestamp_service()

    def test_wrong_old_installer_is_never_executed(self):
        with tempfile.TemporaryDirectory() as tmp, patch('freeze_trust.checked') as command:
            def wrong_bytes(*args, **kwargs):
                args[args.index('--output')+1].write_bytes(b'wrong file')
            command.side_effect = wrong_bytes
            for arch in ('amd64', 'arm64'):
                with self.assertRaisesRegex(ValueError, 'checksum'):
                    baseline_setup(Path(tmp), arch)

    def test_reject_prerelease_as_ga(self):
        with self.assertRaises(ValueError):
            require_newer('1.0.0-rc.1')


class Soak(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.log = Path(folder.name) / 'result'
        self.expected = dict(archive='a' * 64, source='b' * 40, version='1.0.0')
        self.header = dict(candidate=self.expected, seconds=SECONDS, pid=12, desktop_pid=13, start=1000)
        self.result = dict(status='completed', seconds=SECONDS, cycles=SECONDS,
                           monitor_seconds=SECONDS, interrupted_cycles=0)
        self.rows = []
        for elapsed in range(30, SECONDS, 30):
            resources = dict(rss=1024, fds=3, children=0, threads=2)
            self.rows.append(dict(elapsed=elapsed, cycles=elapsed, wall=1000+elapsed,
                                  desktop=dict(pid=13, **resources), worker=resources))

    def verify(self, expected=None):
        self.log.write_text(''.join(json.dumps(r)+'\n' for r in [self.header, *self.rows, self.result]))
        require_soak(self.log, expected or self.expected)

    def test_same_archive_and_source_required(self):
        self.verify()
        for field in self.expected:
            with self.assertRaisesRegex(ValueError, 'wrong candidate'):
                self.verify(dict(self.expected, **{field: 'changed'}))

    def test_duration_and_heartbeat_required(self):
        self.header['seconds'] = 90
        with self.assertRaises(ValueError):
            self.verify()
        self.header['seconds'] = SECONDS
        del self.rows[10:14]
        with self.assertRaises(ValueError):
            self.verify()

    def test_restart_rejected(self):
        self.rows[-1]['desktop']['pid'] += 1
        with self.assertRaises(ValueError):
            self.verify()

    def test_native_release_requires_final_validation(self):
        self.expected['native'] = 'd' * 64
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            self.verify()
        self.result['postflight'] = True
        self.verify()

    def test_invalid_process_samples_do_not_hide_growth(self):
        for key, invalid in [('rss', 0), ('threads', 0), ('children', False), ('fds', None)]:
            with self.subTest(key=key), patch.dict(self.rows[7]['worker'], {key: invalid}):
                with self.assertRaisesRegex(ValueError, 'invalid resource'):
                    self.verify()
        del self.rows[9]['desktop']['threads']
        with self.assertRaisesRegex(ValueError, 'invalid resource'):
            self.verify()

    def test_bool_is_not_a_zero_interruption_count(self):
        self.result['interrupted_cycles'] = False
        with self.assertRaisesRegex(ValueError, 'incomplete'):
            self.verify()

    def test_recompute_memory_growth_even_with_green_summary(self):
        for row in self.rows[-10:]:
            row['desktop']['rss'] += 17 << 20
        with self.assertRaisesRegex(ValueError, 'desktop rss'):
            self.verify()

    def test_summary_alone_cannot_pass(self):
        self.rows = []
        with self.assertRaises(ValueError):
            self.verify()


if __name__ == '__main__':
    unittest.main()
