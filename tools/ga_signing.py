"""Read-only GA signing preflight. Never enumerate identity names in logs."""
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
from urllib.parse import urlsplit


def probe(*command, env=None):
    try:
        return subprocess.run(command, text=True, capture_output=True, env=env, check=True,
                              stdin=subprocess.DEVNULL, timeout=45).stdout
    except (OSError, subprocess.SubprocessError):
        raise ValueError(f'{Path(command[0]).name} signing check failed') from None


def windows_cpu():
    import ctypes
    from ctypes import wintypes
    process, native = wintypes.WORD(), wintypes.WORD()
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    if not kernel.IsWow64Process2(wintypes.HANDLE(-1), ctypes.byref(process), ctypes.byref(native)):
        raise ValueError('cannot identify native Windows runner')
    if process.value:
        raise ValueError('emulated Windows process cannot qualify a native build')
    return {0x8664: 'amd64', 0xaa64: 'arm64'}.get(native.value)


def require_runner(system, arch):
    actual = {'darwin': 'darwin', 'win32': 'windows'}.get(sys.platform)
    cpu = {'arm64': 'arm64', 'aarch64': 'arm64', 'x86_64': 'amd64', 'amd64': 'amd64'}
    if not actual or actual != system or cpu.get(platform.machine().lower()) != arch:
        raise ValueError('runner OS or process architecture differs from target')
    if system == 'darwin' and probe('sysctl', '-in', 'sysctl.proc_translated').strip() == '1':
        raise ValueError('Rosetta cannot qualify an Intel build')
    if system == 'windows' and windows_cpu() != arch:
        raise ValueError('runner hardware differs from Windows target')
    if os.getenv('GITHUB_ACTIONS') == 'true':
        if {'X64': 'amd64', 'ARM64': 'arm64'}.get(os.getenv('RUNNER_ARCH')) != arch:
            raise ValueError('Actions runner architecture differs from target')
        if system == 'windows' and os.getenv('SUPERLINK_HOSTED_RUNNER') != 'github-hosted':
            raise ValueError('Windows installer requires a disposable hosted runner')
    print('OK native runner', system, arch)


def mac_identity():
    choice = os.environ.get('SUPERLINK_MAC_SIGN_IDENTITY', '').strip()
    entries = probe('security', 'find-identity', '-v', '-p', 'codesigning')
    available = re.findall(r'\b([0-9A-Fa-f]{40})\s+"(Developer ID Application: [^"]+)"', entries)
    if not available:
        raise ValueError('no valid Developer ID Application identity with private key')
    matches = {fp.upper() for fp, name in available if choice == name or choice.upper() == fp.upper()}
    if len(matches) != 1:
        raise ValueError('configure a unique SUPERLINK_MAC_SIGN_IDENTITY (name or fingerprint)')
    return matches.pop()


def notary_profile():
    profile = os.environ.get('SUPERLINK_MAC_NOTARY_PROFILE', '').strip()
    if not profile:
        raise ValueError('missing SUPERLINK_MAC_NOTARY_PROFILE')
    response = probe('xcrun', 'notarytool', 'history', '--keychain-profile', profile,
                     '--output-format', 'json')
    if not isinstance(json.loads(response).get('history'), list):
        raise ValueError('cannot validate notary service access')


def windows_identity():
    fingerprint = os.getenv('SUPERLINK_WINDOWS_CERT_SHA1', '').upper()
    if not re.fullmatch('[A-F0-9]{40}', fingerprint):
        raise ValueError('invalid SUPERLINK_WINDOWS_CERT_SHA1')
    return fingerprint


def timestamp_service():
    url = os.getenv('SUPERLINK_WINDOWS_TIMESTAMP_URL', '')
    parsed = urlsplit(url)
    if (parsed.scheme != 'https' or not parsed.hostname or parsed.username is not None
            or parsed.password is not None or parsed.query or parsed.fragment or ' ' in url):
        raise ValueError('configure an HTTPS timestamp URL without embedded credentials')
    return url


def check_windows_store():
    windows_identity()
    probe('pwsh', '-NoProfile', '-NonInteractive', '-Command', r"""
$ErrorActionPreference = 'Stop'
$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object { $_.Thumbprint -eq $env:SUPERLINK_WINDOWS_CERT_SHA1 }
if (!$cert -or !$cert.HasPrivateKey -or !$cert.Verify()) { exit 1 }
""")


def check_windows_publisher(paths):
    windows_identity()
    # Pass paths through a JSON environment value, never as PowerShell code.
    env = dict(os.environ, SUPERLINK_VERIFIED_FILES=json.dumps([str(p.resolve()) for p in paths]))
    probe('pwsh', '-NoProfile', '-NonInteractive', '-Command', r"""
$ErrorActionPreference = 'Stop'
foreach ($path in ($env:SUPERLINK_VERIFIED_FILES | ConvertFrom-Json)) {
    $sig = Get-AuthenticodeSignature -LiteralPath $path
    if ($sig.Status -ne 'Valid' -or !$sig.TimeStamperCertificate -or
        $sig.SignerCertificate.Thumbprint -ne $env:SUPERLINK_WINDOWS_CERT_SHA1) { exit 1 }
}
""", env=env)


def preflight(platform):
    if platform == 'darwin':
        checks = [('Developer ID', mac_identity),
                  ('notarytool', lambda: probe('xcrun', '--find', 'notarytool')),
                  ('stapler', lambda: probe('xcrun', '--find', 'stapler')),
                  ('notary access', notary_profile)]
        for binary in ('codesign', 'spctl'):
            if not shutil.which(binary):
                raise ValueError(f'{binary} not installed')
    elif platform == 'win32':
        from freeze_trust import windows_tool
        checks = [('SignTool', windows_tool), ('cert store', check_windows_store),
                  ('timestamp URL', timestamp_service)]
    else:
        raise ValueError('requires a native macOS or Windows signing runner')
    failures = []
    for label, check in checks:
        try:
            check()
            print('OK', label)
        except (ValueError, RuntimeError, KeyError) as exc:
            print('BLOCKED', label, str(exc))
            failures.append(label)
    if failures:
        raise ValueError('signing unavailable: ' + ', '.join(failures))


if __name__ == '__main__':
    try:
        if len(sys.argv) == 3:
            require_runner(*sys.argv[1:])
        elif len(sys.argv) != 1:
            raise ValueError('usage: ga_signing.py [system arch]')
        preflight(sys.platform)
    except ValueError as error:
        sys.exit(str(error))
