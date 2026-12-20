"""Negative tests for public-release admission. No uploads or installer launches."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid
from unittest.mock import patch

from freeze_trust import BASELINE, baseline_archive, collect, evidence, notarize, require_native_checks, verify_native
from release_platforms import RELEASE_PLATFORMS


class Admission(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.inputs = self.root / 'incoming'
        self.dist = self.root / 'dist'
        self.receipts = self.root / 'qualification'
        self.source = '1' * 40
        for system, arch in RELEASE_PLATFORMS:
            name = f'{system}-{arch}'
            folder = self.inputs / f'dist-{name}'
            folder.mkdir(parents=True)
            (folder / f'build-info-{name}.json').write_text(json.dumps(dict(source=self.source)))
            (folder / f'assets-{name}.json').write_text('[]')
            products = [dict(filename=f'{name}.{suffix}') for suffix in ('zip', 'installer')]
            for product in products:
                (folder / product['filename']).write_bytes(b'candidate')
            (folder / f'downloads-{name}.json').write_text(json.dumps(products))
            proof = evidence(folder, '1.0.0', system, arch, self.source)
            proof['signing'] = (dict(publisher='A'*40, notary={
                part: str(uuid.uuid4()) for part in ('app', 'installer', 'agent')
            }) if system == 'darwin' else dict(publisher='B'*40, timestamped=True))
            (folder / f'qualified-{name}.json').write_text(json.dumps(proof))

    def check(self):
        require_native_checks(self.dist, self.receipts, '1.0.0', self.source)

    def test_real_upgrade_requires_an_older_trusted_baseline(self):
        with patch('freeze_trust.checked') as download:
            for version in (BASELINE, '0.1.0'):
                with self.assertRaisesRegex(ValueError, 'newer'):
                    baseline_archive(self.root, version, 'darwin', 'arm64')
            download.assert_not_called()
            (self.root / f'SuperLink_{BASELINE}_darwin_arm64.zip').write_bytes(b'wrong build')
            with self.assertRaisesRegex(ValueError, 'checksum'):
                baseline_archive(self.root, '1.0.0', 'darwin', 'arm64')

    def test_native_results_are_tied_to_one_build(self):
        collect(self.inputs, self.dist, self.receipts)
        self.check()
        with self.assertRaises(ValueError):
            require_native_checks(self.dist, self.receipts, '1.0.1', self.source)
        with self.assertRaises(ValueError):
            require_native_checks(self.dist, self.receipts, '1.0.0', '2' * 40)
        for name in ('windows-arm64.installer', 'darwin-amd64.zip', 'assets-darwin-arm64.json'):
            target = self.dist / name
            original = target.read_bytes()
            target.write_bytes(b'changed')
            with self.assertRaises(ValueError):
                self.check()
            target.write_bytes(original)
        next(self.receipts.iterdir()).unlink()
        with self.assertRaises(ValueError):
            self.check()

    def test_duplicate_runner_output_fails_before_publication(self):
        for folder in self.inputs.iterdir():
            (folder / 'collision').touch()
        with self.assertRaisesRegex(ValueError, 'conflicting'):
            collect(self.inputs, self.dist, self.receipts)

    def test_unconfigured_local_build_never_submits(self):
        with patch.dict(os.environ, {}, clear=True), patch('freeze_trust.checked') as command:
            notarize(self.root)
            command.assert_not_called()

    def test_failed_notarization_cannot_staple(self):
        env = dict(SUPERLINK_MAC_SIGN_IDENTITY='fixture', SUPERLINK_MAC_NOTARY_PROFILE='fixture')
        with patch.dict(os.environ, env), patch('freeze_trust.checked') as command:
            command.return_value.stdout = '{"status":"Invalid"}'
            with self.assertRaises(RuntimeError):
                notarize(self.root)
            self.assertFalse(any('staple' in call.args for call in command.call_args_list))

    def test_missing_trust_is_fatal_on_both_platforms(self):
        with patch('freeze_trust.checked', side_effect=subprocess.CalledProcessError(1, 'fixture')), \
                patch('freeze_trust.windows_tool', return_value='signtool'):
            for system in ('windows', 'darwin'):
                with self.assertRaises(subprocess.CalledProcessError):
                    verify_native(self.root, self.root / 'installer', system)


if __name__ == '__main__':
    unittest.main()
