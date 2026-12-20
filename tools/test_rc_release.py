"""Cross-platform metadata fixtures. These files are never launched."""
import hashlib
import io
import json
import plistlib
import zipfile
from pathlib import Path
import tempfile
import unittest

from release_notes import render
from release_platforms import RELEASE_PLATFORMS, download_record
from verify_release import APP_ID, check_zip_paths, verify_binary, verify_installer, verify_zip, verify


class ReleaseNotes(unittest.TestCase):
    def test_migration_warning_and_fallback(self):
        with tempfile.TemporaryDirectory() as tmp:
            groups = {'feat': ['example commit']}
            notes = render('0.2.17', Path(tmp), groups, 'v0.2.16', True)
            self.assertIn('备份整个工作区', notes)
            self.assertIn('v0.2.16...v0.2.17', notes)
            self.assertNotIn('example commit', notes)
            self.assertIn('example commit', render('0.0.0-test', Path(tmp), groups))


class Downloads(unittest.TestCase):
    def test_installer_and_update_zip_must_match_the_same_platform(self):
        for system, arch in RELEASE_PLATFORMS:
            with self.subTest(system=system, arch=arch), tempfile.TemporaryDirectory() as tmp:
                self.check_platform(Path(tmp), system, arch)

    def check_platform(self, root, system, arch):
        version = '0.2.0-rc.1'
        archive = root / f'SuperLink_{version}_{system}_{arch}.zip'
        archive.write_bytes(b'PK')
        if system == 'darwin':
            kind = 'dmg'
            installer = root / f'SuperLink-{version}-macos-{arch}.dmg'
            with installer.open('wb') as stream:
                stream.truncate(1 << 20)
        else:
            kind = 'setup'
            installer = root / f'SuperLink-{version}-windows-{arch}-setup.exe'
            installer.write_bytes(binary(system, arch))
            with installer.open('ab') as stream:
                stream.truncate(1 << 20)
        records = [download_record(archive, version, system, arch, 'zip'),
                   download_record(installer, version, system, arch, kind)]
        manifest = root / f'downloads-{system}-{arch}.json'
        manifest.write_text(json.dumps(records))
        verify_installer(root, version, system, arch)
        for field, wrong in [('arch', 'other'), ('size', 1), ('os', 'other'),
                             ('filename', '../other'), ('sha256', '0' * 64), ('url', '')]:
            for index in (0, 1):
                broken = records.copy()
                broken[index] = dict(records[index], **{field: wrong})
                manifest.write_text(json.dumps(broken))
                with self.assertRaises(ValueError):
                    verify_installer(root, version, system, arch)
        manifest.write_text(json.dumps(records + records))
        with self.assertRaises(ValueError):
            verify_installer(root, version, system, arch)
        if system == 'windows':
            for raw in (b'MZ', b'MZ'.ljust(1 << 20, b'\0'), binary(system, arch)[:64].ljust(1 << 20, b'\0')):
                installer.write_bytes(raw)
                records[1] = download_record(installer, version, system, arch, kind)
                manifest.write_text(json.dumps(records))
                with self.assertRaises(ValueError):
                    verify_installer(root, version, system, arch)



def binary(system, arch):
    raw = bytearray(256)
    if system == 'darwin':
        raw[:4] = b'\xcf\xfa\xed\xfe'
        raw[4:8] = (0x0100000c if arch == 'arm64' else 0x01000007).to_bytes(4, 'little')
        raw[12] = 2
    else:
        raw[:2] = b'MZ'
        raw[60] = 64
        raw[64:68] = b'PE\0\0'
        raw[68:70] = (0xaa64 if arch == 'arm64' else 0x8664).to_bytes(2, 'little')
        raw[88:90] = b'\x0b\x02'
    return bytes(raw)


class Packages(unittest.TestCase):
    def test_paths_match_updater_and_have_unambiguous_parents(self):
        prefix = 'SuperLink/'
        def entry(name):
            return zipfile.ZipInfo(prefix + name)
        check_zip_paths([entry('assets/'), entry('assets/icons/icon.png'), entry('COM10')], prefix)
        for name in ('a//', 'logs./a', 'trailing ', 'nul.txt', 'COM1/file', 'lpt9.exe',
                     'a\x00b', '好' * 1400):
            with self.subTest(name=name[:30]), self.assertRaises(ValueError):
                check_zip_paths([entry(name)], prefix)
        for a, b in [('Data', 'data/row'), ('data/row', 'DATA'), ('É', 'e\u0301')]:
            with self.assertRaises(ValueError):
                check_zip_paths([entry(a), entry(b)], prefix)
        special = entry('socket')
        special.external_attr = 0o140777 << 16
        with self.assertRaises(ValueError):
            check_zip_paths([special], prefix)

    def test_native_architecture(self):
        for system, arch in RELEASE_PLATFORMS:
            raw = binary(system, arch)
            verify_binary(io.BytesIO(raw), system, arch, 'fixture')
            for wrong in [b'', raw[:12], binary(system, 'amd64' if arch == 'arm64' else 'arm64'),
                          binary('windows' if system == 'darwin' else 'darwin', arch)]:
                with self.subTest(system=system, arch=arch), self.assertRaises(ValueError):
                    verify_binary(io.BytesIO(wrong), system, arch, 'fixture')

    def test_offline_driver_and_entrypoints(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            version = '0.2.0'
            path = root / f'SuperLink_{version}_darwin_arm64.zip'
            raw = binary('darwin', 'arm64')
            marker = dict(id=APP_ID, os='darwin', arch='arm64', version=version,
                          executable='Contents/MacOS/superlink', helper='Contents/MacOS/update-helper')
            driver = dict(type='sqlite', sha256=hashlib.sha256(raw).hexdigest(),
                          revision='rust-0.2.0', protocol='json-lines-v3-rust', source='application-bundle')

            def make(fault):
                record = driver.copy()
                if fault in ('protocol', 'revision', 'source', 'sha256'):
                    record[fault] = ''
                bundle = dict(schema=1, os='darwin', arch='arm64', drivers=[record])
                with zipfile.ZipFile(path, 'w') as archive:
                    def entry(name, data, mode=0o755):
                        info = zipfile.ZipInfo('SuperLink.app/Contents/' + name)
                        info.external_attr = mode << 16
                        archive.writestr(info, data)
                    for name in ('LICENSE', 'NOTICE', 'THIRD_PARTY_NOTICES.md'):
                        entry('Resources/' + name, b'' if fault == 'notice' else b'fixture')
                    entry('Info.plist', plistlib.dumps(dict(
                        CFBundleName='SuperLink', CFBundleIdentifier=APP_ID,
                        CFBundleExecutable='superlink', CFBundlePackageType='APPL',
                        CFBundleVersion='1.0.1' if fault == 'plist' else version,
                        CFBundleShortVersionString=version)))
                    entry('Resources/superlink.package.json', json.dumps(marker))
                    entry('Resources/drivers/bundle.json', json.dumps(bundle))
                    entry('MacOS/superlink', raw)
                    entry('MacOS/update-helper', binary('darwin', 'amd64') if fault == 'helper' else raw)
                    if fault != 'missing':
                        entry('Resources/drivers/sqlite-driver-agent', raw,
                              0o600 if fault == 'permission' else 0o755)
                    if fault == 'alias':
                        entry('MacOS/./superlink', raw)

            for fault in ('protocol', 'revision', 'source', 'sha256', 'helper', 'permission', 'missing', 'alias',
                          'notice', 'plist'):
                make(fault)
                with self.subTest(fault=fault), self.assertRaises((ValueError, KeyError)):
                    verify_zip(path, version, 'darwin', 'arm64')
            make(None)
            verify_zip(path, version, 'darwin', 'arm64')
            info = dict(version=version, os='darwin', arch='arm64')
            (root / 'build-info-darwin-arm64.json').write_text(json.dumps(info))
            app = dict(download_record(path, version, 'darwin', 'arm64', 'zip'), id='superlink', kind='app')
            (root / 'assets-darwin-arm64.json').write_text(json.dumps([app]))
            with self.assertRaisesRegex(ValueError, 'missing release drivers'):
                verify(root, version, [('darwin', 'arm64')], require_all_drivers=True)


if __name__ == '__main__':
    unittest.main()
