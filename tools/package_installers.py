#!/usr/bin/env python3
"""Native macOS DMG and Windows Inno Setup installers."""
import argparse
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

from freeze_trust import notarize, sign_windows
from release_platforms import download_record, version_text, RELEASE_PLATFORMS

ROOT = Path(__file__).resolve().parent.parent


def run(args):
    subprocess.run([str(a) for a in args], check=True, timeout=600)


def create_windows_icon(destination):
    png = (ROOT / 'assets/branding/superlink.png').read_bytes()
    if png[:8] != b'\x89PNG\r\n\x1a\n' or struct.unpack('>II', png[16:24]) != (256, 256):
        raise ValueError('installer icon must be a 256px PNG')
    destination.write_bytes(struct.pack('<HHH', 0, 1, 1) +
                            struct.pack('<BBBBHHII', 0, 0, 0, 0, 1, 32, len(png), 22) + png)


def macos_installer(bundle, dist, version, arch, temporary):
    source = temporary / 'disk'
    source.mkdir()
    shutil.copytree(bundle, source / 'SuperLink.app')
    (source / 'Applications').symlink_to('/Applications', target_is_directory=True)
    (source / '安装说明.txt').write_text('将 SuperLink 拖入 Applications 后打开。\n'
        '用户数据保存在系统配置目录，不在安装包中。\n'
        '连接局域网数据库或 SSH 服务器时，请允许 SuperLink 访问本地网络。\n'
        '若已拒绝，请前往系统设置 → 隐私与安全性 → 本地网络，启用 SuperLink 后重新测试。\n'
        '未使用开发者证书签名及 Apple 公证时，首次打开可能需要在系统设置中允许。\n')
    target = dist / f'SuperLink-{version}-macos-{arch}.dmg'
    run(['hdiutil', 'create', '-ov', '-format', 'UDZO', '-volname',
         f'SuperLink {version}', '-srcfolder', source, target])
    notarize(target)
    run(['hdiutil', 'verify', target])
    return [(target, 'dmg')]


def windows_installer(bundle, dist, version, arch, temporary):
    icon = temporary / 'superlink.ico'
    create_windows_icon(icon)
    compiler = shutil.which('ISCC') or shutil.which('ISCC.exe')
    if not compiler:
        candidate = Path(os.environ.get('ProgramFiles(x86)', r'C:\Program Files (x86)')) / 'Inno Setup 6/ISCC.exe'
        if candidate.is_file():
            compiler = str(candidate)
    if not compiler:
        raise RuntimeError('Inno Setup 6.3+ is required; install it before packaging')
    run([compiler, f'/DVersion={version}', f'/DArchitecture={arch}',
         f'/DSourceDir={bundle}', f'/DOutputDirectory={dist}', f'/DIconFile={icon}',
         ROOT / 'packaging/windows.iss'])
    target = dist / f'SuperLink-{version}-windows-{arch}-setup.exe'
    with target.open('rb') as stream:
        if stream.read(2) != b'MZ':
            raise RuntimeError('Windows installer was not generated')
    sign_windows(target)
    return [(target, 'setup')]


def package(dist, binary, version, goos, arch):
    version = version_text(version)
    if (goos, arch) not in RELEASE_PLATFORMS:
        raise ValueError('unsupported platform')
    bundle = binary / ('SuperLink.app' if goos == 'darwin' else 'SuperLink')
    resources = bundle / 'Contents/Resources' if goos == 'darwin' else bundle
    marker = json.loads((resources / 'superlink.package.json').read_text())
    if (marker['version'], marker['os'], marker['arch']) != (version, goos, arch):
        raise ValueError('bundle identity differs from installer target')
    zip_path = dist / f'SuperLink_{version}_{goos}_{arch}.zip'
    if not zip_path.is_file():
        raise ValueError('build the application ZIP before installers')
    makers = {'darwin': macos_installer, 'windows': windows_installer}
    with tempfile.TemporaryDirectory(prefix='superlink-package-') as name:
        products = makers[goos](bundle, dist, version, arch, Path(name))
    records = [download_record(zip_path, version, goos, arch, 'zip')]
    records += [download_record(p, version, goos, arch, fmt) for p, fmt in products]
    (dist / f'downloads-{goos}-{arch}.json').write_text(json.dumps(records, indent=2) + '\n')
    print(f'Created {len(products)} installers for {goos}/{arch}')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--version', required=True)
    parser.add_argument('--dist', type=Path, default=ROOT / 'dist')
    parser.add_argument('--bin', type=Path, default=ROOT / 'bin')
    parser.add_argument('--os', choices=['darwin', 'windows'])
    parser.add_argument('--arch', choices=['amd64', 'arm64'])
    args = parser.parse_args()
    if not args.os or not args.arch:
        parser.error('--os and --arch are required on this branch')
    goos, arch = args.os, args.arch
    package(args.dist.resolve(), args.bin.resolve(), args.version, goos, arch)


if __name__ == '__main__':
    main()
