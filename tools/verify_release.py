#!/usr/bin/env python3
"""Fail closed on missing platforms, stale builds and corrupt release assets.

Check the application ZIP and the native installer against the same release.
"""
import argparse
import base64
from bisect import bisect_left
import hashlib
import json
from pathlib import Path, PurePosixPath
import plistlib
import re
import unicodedata
import zipfile
from release_integrity import SUMS, inventory, sums_bytes

from release_platforms import (
    PLATFORMS,
    BASE_URL, DRIVER_BASE_URL,
    RELEASE_PLATFORMS,
    digest,
    platform_drivers,
    version_text,
    download_record,
)

APP_ID = 'io.github.ealink1.superlink'
ARTIFACT_NAME = re.compile(r'[A-Za-z0-9][A-Za-z0-9._-]{0,160}')


def read_json(path):
    return json.loads(path.read_text())


def verify_artifact_file(dist, record, version, goos, arch, names):
    name = record['filename']
    if not ARTIFACT_NAME.fullmatch(name):
        raise ValueError('unsafe artifact filename: ' + name)
    if name in names:
        raise ValueError('duplicate artifact filename: ' + name)
    names.add(name)
    if (record['os'], record['arch']) != (goos, arch):
        raise ValueError('artifact platform mismatch: ' + name)
    if '/releases/download/v' + version + '/' not in record['url']:
        raise ValueError('artifact download URL/version mismatch: ' + name)
    path = dist / name
    if path.is_symlink() or not path.is_file():
        raise ValueError('missing or linked artifact: ' + name)
    if path.stat().st_size != record['size'] or digest(path) != record['sha256']:
        raise ValueError('artifact checksum/size mismatch: ' + name)


def verify_installer(dist, version, goos, arch):
    """The double-click installer must be present and match its platform."""
    wanted = 'dmg' if goos == 'darwin' else 'setup'
    records = read_json(dist / f'downloads-{goos}-{arch}.json')
    installer = (f'SuperLink-{version}-macos-{arch}.dmg' if goos == 'darwin'
                 else f'SuperLink-{version}-windows-{arch}-setup.exe')
    expected = {wanted: installer, 'zip': f'SuperLink_{version}_{goos}_{arch}.zip'}
    if len(records) != 2 or {r['format'] for r in records} != set(expected):
        raise ValueError(f'invalid download list for {goos}/{arch}')
    for record in records:
        name = expected[record['format']]
        path = dist / name
        if not path.is_file() or path.is_symlink():
            raise ValueError(f'missing or linked download: {name}')
        canonical = download_record(path, version, goos, arch, record['format'])
        if any(record.get(k) != v for k, v in canonical.items()):
            raise ValueError(f'download metadata mismatch: {name}')
    path = dist / installer
    if path.stat().st_size < 1 << 20:
        raise ValueError(f'installer is implausibly small: {installer}')
    if goos == 'windows':
        # Inno Setup's launcher can be 32-bit even for a 64-bit payload.
        with path.open('rb') as stream:
            header = stream.read(64)
            offset = int.from_bytes(header[60:64], 'little')
            if not header.startswith(b'MZ') or not 64 <= offset <= path.stat().st_size - 26:
                raise ValueError('invalid installer DOS header')
            stream.seek(offset)
            pe = stream.read(26)
            if pe[:4] != b'PE\0\0' or pe[24:26] not in (b'\x0b\x01', b'\x0b\x02'):
                raise ValueError('invalid installer PE header')


def verify_binary(stream, goos, arch, name):
    """Check the native executable format and CPU without launching the artifact."""
    raw = stream.read(65536)
    arm = arch == 'arm64'
    if goos == 'darwin':
        magic = b'\xcf\xfa\xed\xfe'
        cpu = 0x0100000c if arm else 0x01000007
        valid = (len(raw) >= 32 and raw.startswith(magic)
                 and int.from_bytes(raw[4:8], 'little') == cpu
                 and int.from_bytes(raw[12:16], 'little') == 2)
    elif goos == 'windows':
        offset = int.from_bytes(raw[60:64], 'little')
        valid = (raw.startswith(b'MZ') and 64 <= offset <= len(raw)-26
                 and raw[offset:offset+4] == b'PE\0\0'
                 and int.from_bytes(raw[offset+4:offset+6], 'little') == (0xaa64 if arm else 0x8664)
                 and raw[offset+24:offset+26] == b'\x0b\x02')
    else:
        valid = (len(raw) >= 64 and raw.startswith(b'\x7fELF\x02\x01')
                 and int.from_bytes(raw[18:20], 'little') == (183 if arm else 62))
    if not valid:
        raise ValueError('invalid executable format or CPU: ' + name)


def read_member(archive, name, limit):
    if archive.getinfo(name).file_size > limit:
        raise ValueError('oversized package metadata: ' + name)
    return archive.read(name)


def verify_entry(archive, name, goos, arch):
    if goos != 'windows' and not (archive.getinfo(name).external_attr >> 16) & 0o111:
        raise ValueError('package executable mode missing: ' + name)
    with archive.open(name) as stream:
        verify_binary(stream, goos, arch, name)


def check_zip_paths(entries, prefix):
    """Reject packages the native updater cannot stage, before submission."""
    seen, files = set(), set()
    for item in entries:
        raw = item.orig_filename
        p = PurePosixPath(raw)
        if (not raw.startswith(prefix) or len(raw.encode('utf-8')) > 4096
                or any(c in raw for c in ('\\', ':', '\0', '//'))
                or p.as_posix() != raw.rstrip('/') or '..' in p.parts
                or any(part.endswith(('.', ' ')) or re.fullmatch(
                    r'CON|PRN|AUX|NUL|(?:COM|LPT)[1-9]', part.split('.')[0].upper())
                       for part in p.parts)):
            raise ValueError('unsafe application ZIP path')
        kind = (item.external_attr >> 16) & 0o170000
        if kind not in (0, 0o040000 if item.is_dir() else 0o100000):
            raise ValueError('link, special file or mismatched directory in application ZIP')
        name = unicodedata.normalize('NFC', raw.rstrip('/')).casefold()
        if name in seen:
            raise ValueError('duplicate or conflicting application ZIP path')
        seen.add(name)
        if not item.is_dir():
            files.add(name)
    names = sorted(seen)
    for name in files:
        start = bisect_left(names, name + '/')
        if start < len(names) and names[start].startswith(name + '/'):
            raise ValueError('file used as directory in application ZIP')


def verify_zip(path, version, goos, arch):
    prefix = 'SuperLink.app/' if goos == 'darwin' else 'SuperLink/'
    resources = prefix + 'Contents/Resources/' if goos == 'darwin' else prefix
    executables = prefix + 'Contents/MacOS/' if goos == 'darwin' else prefix
    suffix = '.exe' if goos == 'windows' else ''
    with zipfile.ZipFile(path) as archive:
        entries = archive.infolist()
        if len(entries) > 5000 or sum(e.file_size for e in entries) > 2 << 30:
            raise ValueError('application ZIP exceeds update limits')
        check_zip_paths(entries, prefix)
        if archive.testzip() is not None:
            raise ValueError('application ZIP CRC mismatch')
        for notice in ('LICENSE', 'NOTICE', 'THIRD_PARTY_NOTICES.md'):
            if archive.getinfo(resources + notice).file_size == 0:
                raise ValueError('empty distribution notice: ' + notice)
        if goos == 'darwin':
            plist = plistlib.loads(read_member(archive, prefix + 'Contents/Info.plist', 1 << 20))
            expected = dict(CFBundleName='SuperLink', CFBundleIdentifier=APP_ID,
                            CFBundleExecutable='superlink', CFBundlePackageType='APPL',
                            CFBundleVersion=version, CFBundleShortVersionString=version)
            if any(plist.get(key) != value for key, value in expected.items()):
                raise ValueError('macOS application identity mismatch')
        if goos == 'windows':
            icon = read_member(archive, resources + 'superlink.ico', 8 << 20)
            png = read_member(archive, resources + 'superlink.png', 8 << 20)
            if not icon.startswith(b'\x00\x00\x01\x00') or not png or icon[22:] != png:
                raise ValueError('Windows shortcut icon missing or inconsistent')
        marker = json.loads(read_member(archive, resources + 'superlink.package.json', 4096))
        if (marker['id'], marker['version'], marker['os'], marker['arch']) != (
            APP_ID,
            version,
            goos,
            arch,
        ):
            raise ValueError('application ZIP identity mismatch')
        for field, name in [('executable', 'superlink' + suffix), ('helper', 'update-helper' + suffix)]:
            if marker.get(field) != executables.removeprefix(prefix) + name:
                raise ValueError('package entry point mismatch: ' + field)
            verify_entry(archive, executables + name, goos, arch)
        bundle = json.loads(read_member(archive, resources + 'drivers/bundle.json', 1 << 20))
        if (bundle['schema'], bundle['os'], bundle['arch']) != (1, goos, arch):
            raise ValueError('bundled driver identity mismatch')
        if len(bundle['drivers']) != 1 or bundle['drivers'][0]['type'] != 'sqlite':
            raise ValueError('offline SQLite driver missing')
        driver = bundle['drivers'][0]
        if (driver.get('protocol') != 'json-lines-v3-rust' or not driver.get('revision', '').strip()
                or driver.get('source') != 'application-bundle'):
            raise ValueError('invalid bundled SQLite compatibility metadata')
        name = resources + 'drivers/sqlite-driver-agent' + suffix
        verify_entry(archive, name, goos, arch)
        with archive.open(name) as stream:
            actual = hashlib.file_digest(stream, 'sha256').hexdigest()
        if bundle['drivers'][0]['sha256'] != actual:
            raise ValueError('bundled SQLite checksum mismatch')
        return driver['revision']


def verify(dist, version, platforms=None, public_key=None, require_all_drivers=False):
    version = version_text(version)
    platforms = tuple(platforms) if platforms is not None else RELEASE_PLATFORMS
    names = set()
    driver_ids = {}
    for goos, arch in platforms:
        info = read_json(dist / f'build-info-{goos}-{arch}.json')
        if (info['version'], info['os'], info['arch']) != (version, goos, arch):
            raise ValueError(f'stale build metadata: {goos}/{arch}')
        if public_key is not None and info['releasePublicKey'] != public_key:
            raise ValueError(f'compiled release key mismatch: {goos}/{arch}')
        assets = read_json(dist / f'assets-{goos}-{arch}.json')
        identities = set()
        supportable = set(platform_drivers(goos, arch))
        for record in assets:
            identity = (record['kind'], record['id'])
            if identity in identities:
                raise ValueError(f'duplicate artifact identity: {goos}/{arch} {identity}')
            identities.add(identity)
            verify_artifact_file(dist, record, version, goos, arch, names)
            if record['kind'] not in ('driver', 'app'):
                raise ValueError('unknown release artifact kind')
            if record['kind'] == 'driver':
                suffix = '.exe' if goos == 'windows' else ''
                filename = f"{record['id']}-agent_{version}_{goos}_{arch}{suffix}"
                if record['filename'] != filename or record['url'] != DRIVER_BASE_URL+'v'+version+'/'+filename:
                    raise ValueError('driver artifact name or URL mismatch')
                with (dist / filename).open('rb') as stream:
                    verify_binary(stream, goos, arch, filename)
                if record['id'] not in supportable:
                    raise ValueError(f'driver unavailable on {goos}/{arch}: {record["id"]}')
                if (
                    not record.get('revision')
                    or record.get('protocol') != 'json-lines-v3-rust'
                ):
                    raise ValueError(
                        'driver compatibility metadata missing: ' + record['filename']
                    )
        apps = [record for record in assets if record['kind'] == 'app']
        if len(apps) != 1 or apps[0]['id'] != 'superlink':
            raise ValueError(f'exactly one application package is required: {goos}/{arch}')
        filename = f'SuperLink_{version}_{goos}_{arch}.zip'
        if apps[0]['filename'] != filename or apps[0]['url'] != BASE_URL+'v'+version+'/'+filename:
            raise ValueError('application artifact name or URL mismatch')
        revision = verify_zip(dist / filename, version, goos, arch)
        drivers = {r['id']: r for r in assets if r['kind'] == 'driver'}
        driver_ids[goos, arch] = set(drivers)
        if require_all_drivers and drivers.keys() != supportable:
            raise ValueError(f'missing release drivers on {goos}/{arch}: {sorted(supportable-drivers.keys())}')
        if 'sqlite' in drivers and drivers['sqlite']['revision'] != revision:
            raise ValueError('offline and standalone SQLite revisions disagree')
        verify_installer(dist, version, goos, arch)
    # 驱动可以整体不发（仅应用发布），但不能只在部分受支持平台上出现，
    # 否则客户端会在缺失平台上找不到更新。
    for driver in sorted(set().union(*driver_ids.values())):
        for goos, arch in platforms:
            if driver not in platform_drivers(goos, arch):
                continue
            if driver not in driver_ids[goos, arch]:
                raise ValueError(f'driver missing on {goos}/{arch}: {driver}')
    return names


def write_checksums(dist):
    records = inventory(dist)
    (dist / SUMS).write_bytes(sums_bytes(records))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--dist', type=Path, default=Path('dist'))
    parser.add_argument('--version', required=True)
    parser.add_argument('--platform', action='append', help='e.g. darwin/arm64')
    parser.add_argument('--public-key')
    parser.add_argument('--require-all-drivers', action='store_true')
    parser.add_argument('--checksums', action='store_true')
    args = parser.parse_args()
    platforms = (
        [tuple(p.split('/')) for p in args.platform] if args.platform else RELEASE_PLATFORMS
    )
    if any(p not in PLATFORMS for p in platforms) or len(platforms) != len(set(platforms)):
        parser.error('invalid or duplicate platform')
    if args.public_key:
        base64.b64decode(args.public_key, validate=True)
    verify(args.dist, args.version, platforms, args.public_key, args.require_all_drivers)
    if args.checksums:
        write_checksums(args.dist)
    print(f'Verified {len(platforms)} platform(s): packages, bundled SQLite and driver metadata')


if __name__ == '__main__':
    main()
