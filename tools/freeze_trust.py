"""Native signature checks and evidence for the exact files being published."""
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile

from release_platforms import BASE_URL, RELEASE_PLATFORMS, digest, version_text
from ga_signing import check_windows_publisher, mac_identity, timestamp_service, windows_identity
from ga_receipts import apple_submissions, record_notary, validate_signing

# Pinned from the verified stable manifest. Review together when advancing
# the migration baseline. Do not select a moving "latest" during a release.
BASELINE = '0.2.16'
BASELINE_DIGESTS = {
    'darwin-amd64': '139010788ddd0dece9dcd68b1ec81593a151e2d16af1d03c434814556a387b15',
    'darwin-arm64': '9c7e5d4e1915cc4064ef95006a8a260220018bf35011d01313e6295743c90fce',
    'windows-amd64': 'db890e77a772faf570a2cefcd5a96e3d80d4eb5000c8fadc4dbf14ae41cf8637',
    'windows-arm64': 'db9b808aeb76eb0db76e6403396823829a19c947dbe8b93d4b14de2cda5e56c6',
}
# Native installer digests from the immutable v0.2.16 release asset list.
SETUP_DIGESTS = {
    'amd64': '373a86b30fb35b91ebced598012b6ff41b814f543c2de98ff4894d3ebac527c3',
    'arm64': '0af1308eef790eed0c10d4b1c3ff81d61ea882b51af6058033d4705b5dd5accb',
}

# The development tree may still have the version of the last release.
# This predecessor is for unsigned rehearsals only. Its ZIP digests were
# verified against the signed 0.2.15 manifest.
REHEARSAL_BASELINE = '0.2.15'
REHEARSAL_DIGESTS = {
    'darwin-amd64': '1db8eb632065acfbf14d830fc44626fcc380d099c8030b59ca37b2ef8661d588',
    'darwin-arm64': 'dfe1f78add8fa5c89a2c94c1006b2f6f8ce05a56af0d1499b3d1e1997586024d',
    'windows-amd64': 'd436d53b38befa20950638b58d2b42558aaf11e6b088ba9d03202a95901537f6',
    'windows-arm64': '229c09bf4a4a1aaaf49a80a25672f80a8663c3522248768f1437a8e28864ea67',
    'setup-amd64': '17589c67b48b8775600bcf217ab57ea9e599d3fe791849d666ca9f26ef56a3ee',
    'setup-arm64': 'dbd39834aed03eae21ab8c34f5355a01d3c29df638dd83ce07bcd18970ffbfe3',
}


def require_newer(version):
    core = version_text(version)
    if '-' in core:
        raise ValueError('GA requires a stable release version')
    if tuple(map(int, core.split('.'))) <= tuple(map(int, BASELINE.split('.'))):
        raise ValueError('release must be newer than the migration baseline')


def baseline_archive(base, version, system, arch):
    require_newer(version)
    archive = base / f'SuperLink_{BASELINE}_{system}_{arch}.zip'
    return download_baseline(archive, BASELINE_DIGESTS[f'{system}-{arch}'])


def baseline_setup(base, arch):
    installer = base / f'SuperLink-{BASELINE}-windows-{arch}-setup.exe'
    return download_baseline(installer, SETUP_DIGESTS[arch])


def rehearsal_inputs(base, version, system, arch):
    if version != BASELINE:
        return BASELINE, baseline_archive(base, version, system, arch), None
    old = REHEARSAL_BASELINE
    archive = download_baseline(base / f'SuperLink_{old}_{system}_{arch}.zip',
                                REHEARSAL_DIGESTS[f'{system}-{arch}'], old)
    setup = None
    if system == 'windows':
        setup = download_baseline(base / f'SuperLink-{old}-windows-{arch}-setup.exe',
                                  REHEARSAL_DIGESTS[f'setup-{arch}'], old)
    return old, archive, setup


def download_baseline(archive, expected, version=BASELINE):
    checked('curl', '--fail', '--silent', '--show-error', '--location', '--proto', '=https',
            '--retry', '2', '--max-filesize', '134217728', '--output', archive,
            f'{BASE_URL}v{version}/{archive.name}', timeout=300)
    if digest(archive) != expected:
        raise ValueError('migration baseline checksum mismatch')
    return archive


def checked(*args, timeout=180):
    return sp.run(args, capture_output=True, text=True, check=True, timeout=timeout)


def windows_tool():
    if path := shutil.which('signtool.exe'):
        return path
    sdk = Path(os.environ['ProgramFiles(x86)']) / 'Windows Kits/10/bin'
    matches = sorted(sdk.glob('*/x64/signtool.exe'), reverse=True)
    if not matches:
        raise RuntimeError('Windows SDK SignTool required')
    return str(matches[0])


def sign_windows(path):
    if not os.environ.get('SUPERLINK_WINDOWS_CERT_SHA1'):
        return
    checked(windows_tool(), 'sign', '/sha1', windows_identity(), '/fd', 'SHA256', '/tr', timestamp_service(),
            '/td', 'SHA256', path)


def notarize(path, *, standalone=False):
    """Only explicitly configured release builds submit anything to Apple."""
    profile = os.environ.get('SUPERLINK_MAC_NOTARY_PROFILE')
    if not profile:
        return
    identity = os.environ.get('SUPERLINK_MAC_SIGN_IDENTITY')
    if not identity or identity == '-':
        raise ValueError('notarization requires a Developer ID identity')
    with tempfile.TemporaryDirectory(prefix='superlink-notary-') as tmp:
        if standalone or path.is_dir():
            upload = Path(tmp) / 'SuperLink.zip'
            checked('ditto', '-c', '-k', '--keepParent', path, upload)
        else:
            checked('codesign', '--force', '--timestamp', '--sign', identity, path)
            upload = path
        result = checked('xcrun', 'notarytool', 'submit', upload, '--keychain-profile', profile,
                         '--wait', '--output-format', 'json', timeout=1800)
        response = json.loads(result.stdout)
        if response.get('status') != 'Accepted':
            raise RuntimeError('Apple notarization did not return Accepted')
    if standalone:
        # A bare Mach-O cannot carry a stapled ticket. Test Gatekeeper on the
        # same signed bytes that all standalone driver names will distribute.
        for binary in (path.iterdir() if path.is_dir() else [path]):
            checked('spctl', '--assess', '--type', 'execute', binary)
        record_notary(path, response, True)
        return
    checked('xcrun', 'stapler', 'staple', path)
    checked('xcrun', 'stapler', 'validate', path)
    record_notary(path, response, False)


def verify_native(app, installer, system, agents=()):
    if system == 'darwin':
        checked('codesign', '--verify', '--deep', '--strict', app)
        identity = mac_identity()
        for path in (app, installer, app / 'Contents/MacOS/update-helper',
                     app / 'Contents/Resources/drivers/sqlite-driver-agent', *agents):
            checked('codesign', '--verify', '--strict', '-R=anchor apple generic and '
                    'certificate leaf[field.1.2.840.113635.100.6.1.13] exists and '
                    f'certificate leaf = H"{identity}"', path)
        for path in (app, installer):
            checked('xcrun', 'stapler', 'validate', path)
        checked('spctl', '--assess', '--type', 'execute', app)
        checked('spctl', '--assess', '--type', 'open', '--context', 'context:primary-signature', installer)
        return dict(publisher=identity, notary=apple_submissions(app, installer, agents, checked))
    elif system == 'windows':
        binaries = (installer, app / 'superlink.exe', app / 'update-helper.exe',
                    app / 'drivers/sqlite-driver-agent.exe', *agents)
        for path in binaries:
            checked(windows_tool(), 'verify', '/pa', '/all', '/tw', path)
        check_windows_publisher(binaries)
        return dict(publisher=windows_identity(), timestamped=True)
    else:
        raise ValueError('unsupported release OS')


def evidence(dist, version, system, arch, source):
    """Bind a native test result to one build and both downloadable files."""
    platform = f'{system}-{arch}'
    build = dist / f'build-info-{platform}.json'
    info = json.loads(build.read_text())
    if not source or info['source'] != source:
        raise ValueError(f'build source mismatch on {platform}')
    downloads = json.loads((dist / f'downloads-{platform}.json').read_text())
    return dict(version=version, os=system, arch=arch, source=source,
                build=digest(build), baseline=BASELINE_DIGESTS[platform],
                assets=digest(dist / f'assets-{platform}.json'),
                downloads={x['filename']: digest(dist / x['filename']) for x in downloads})


def check_receipt(dist, path, version, system, arch, source):
    if not path.is_file() or path.is_symlink() or path.stat().st_size > 65536:
        raise ValueError(f'missing native release checks for {system}/{arch}')
    actual = json.loads(path.read_bytes())
    signing = actual.pop('signing', None)
    if actual != evidence(dist, version, system, arch, source):
        raise ValueError(f'stale native release checks for {system}/{arch}')
    validate_signing(signing, system)
    return signing


def require_native_checks(dist, directory, version, source):
    publishers = {}
    submissions = set()
    for system, arch in RELEASE_PLATFORMS:
        path = directory / f'qualified-{system}-{arch}.json'
        signing = check_receipt(dist, path, version, system, arch, source)
        if publishers.setdefault(system, signing['publisher']) != signing['publisher']:
            raise ValueError(f'inconsistent {system} signing identities across architectures')
        if system == 'darwin':
            ids = {value.lower() for value in signing['notary'].values()}
            if submissions & ids:
                raise ValueError('reused notary receipt across architectures')
            submissions.update(ids)


def collect(incoming, dist, qualification):
    """Reject missing platforms and collisions before merging runner outputs."""
    expected = {f'dist-{system}-{arch}' for system, arch in RELEASE_PLATFORMS}
    if {path.name for path in incoming.iterdir()} != expected:
        raise ValueError('incomplete or unexpected release matrix')
    dist.mkdir()
    qualification.mkdir()
    for folder in sorted(incoming.iterdir()):
        if folder.is_symlink() or not folder.is_dir():
            raise ValueError('unexpected platform archive')
        for path in folder.iterdir():
            if path.is_symlink() or not path.is_file():
                raise ValueError('unexpected platform product')
            directory = dist
            if path.name.startswith('qualified-'):
                if path.name != 'qualified-' + folder.name.removeprefix('dist-') + '.json':
                    raise ValueError('misplaced native check')
                directory = qualification
            target = directory / path.name
            if target.exists():
                raise ValueError(f'conflicting release product: {path.name}')
            path.rename(target)


if __name__ == '__main__':
    collect(Path('incoming'), Path('dist'), Path('qualification'))
