#!/usr/bin/env python3
"""Upload verified assets to draft releases, then optionally publish them.

对齐 Go 分支的 `tools/publish_release.py`：先校验本地 dist 完整，再按仓库分流
上传。应用包与说明进应用仓库；驱动包、签名清单与校验和进独立驱动仓库，因为
清单里的驱动下载地址指向后者。两个草稿都复核通过后，先放开驱动、再放开应用，
让客户端在发现新版本时驱动链接已可用。
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

from release_platforms import (
    APP_REPO,
    DRIVER_REPO,
    RELEASE_PLATFORMS,
    RELEASE_RUNNERS,
    version_text,
)
from verify_release import verify
from release_integrity import (NOTES, SUMS, check_build, check_inventory, check_staging,
                               compare_inventory, inventory, sums_bytes)
from freeze_trust import require_native_checks, require_newer
from ga_soak import NAME as SOAK_LOG, identity, require_soak

METADATA = ['assets-{}-{}.json', 'build-info-{}-{}.json']
INSTALLER_FORMATS = {'dmg', 'setup'}
SIGNED = ['manifest.json', 'manifest.json.sig']


def gh(*args, repo=APP_REPO):
    env = dict(os.environ)
    token = env.get('SUPERLINK_DRIVER_RELEASE_TOKEN')
    if repo == DRIVER_REPO and token:
        env['GH_TOKEN'] = token
    return subprocess.check_output(
        ['gh', *args], text=True, stderr=subprocess.PIPE, timeout=1800, env=env
    )


def check_workflow_matrix(workflow):
    """工作流矩阵必须与 `RELEASE_PLATFORMS` 完全一致，否则产物会被漏检或漏发。

    用正则而不是 YAML 解析器：发布 job 只保证有标准库，不额外安装 PyYAML。
    """
    block = re.search(
        r'^ {6}matrix:\n(.*?)(?=^ {6}\S)', workflow, re.MULTILINE | re.DOTALL
    )
    if block is None:
        raise ValueError('release workflow has no build matrix')
    entries = re.findall(
        r'^ +- runner: +([\w.-]+)\s+goos: +(\w+)\s+goarch: +(\w+)', block.group(1), re.MULTILINE
    )
    expected = [(RELEASE_RUNNERS[platform], *platform) for platform in RELEASE_PLATFORMS]
    if sorted(entries) != sorted(expected) or block.group(1).count('- runner:') != len(expected):
        raise ValueError('release matrix runner/platform pairs differ from supported platforms')


def present_platforms(dist):
    return [
        (goos, arch)
        for goos, arch in RELEASE_PLATFORMS
        if (dist / f'assets-{goos}-{arch}.json').is_file()
    ]


def classify(dist, version, *, public=False):
    """校验 dist 并按仓库分流，返回 {repo: {文件名}}。"""
    platforms = present_platforms(dist)
    if not platforms:
        raise ValueError('no platform assets found in ' + str(dist))
    expected = {(goos, arch) for goos, arch in RELEASE_PLATFORMS}
    if set(platforms) != expected:
        raise ValueError(
            f'release covers {sorted(platforms)}, expected {sorted(expected)}'
        )
    key = os.environ.get('SUPERLINK_RELEASE_PUBLIC_KEY', '').strip() if public else None
    if public and not key:
        raise ValueError('public release requires the configured verification key')
    verify(dist, version, platforms, public_key=key, require_all_drivers=public)

    app_files, driver_files = set(), set()
    for goos, arch in platforms:
        for pattern in METADATA:
            app_files.add(pattern.format(goos, arch))
        for record in json.loads((dist / f'assets-{goos}-{arch}.json').read_text()):
            if record['kind'] == 'driver':
                driver_files.add(record['filename'])
            else:
                app_files.add(record['filename'])
        # DMG / setup.exe 是双击安装包，不进签名清单，只作为额外下载项上传。
        downloads = dist / f'downloads-{goos}-{arch}.json'
        if downloads.is_file():
            app_files.add(downloads.name)
            for record in json.loads(downloads.read_text()):
                if record['format'] in INSTALLER_FORMATS:
                    app_files.add(record['filename'])
    app_files.add(NOTES)
    signed = [name for name in SIGNED if (dist / name).exists()]
    if signed and len(signed) != len(SIGNED):
        raise ValueError('incomplete signed manifest')
    # 签名清单是客户端读取的入口，两个仓库都放一份，便于各自校验。
    app_files.update(signed)
    driver_files.update(signed)
    app_files.add(SUMS)
    driver_files.add(SUMS)
    return {APP_REPO: app_files, DRIVER_REPO: driver_files}


def find_release(repo, tag):
    pages = json.loads(gh('api', '--paginate', '--slurp',
                          f'repos/{repo}/releases?per_page=100', repo=repo))
    matches = [r for page in pages for r in page if r['tag_name'] == tag]
    if len(matches) > 1:
        raise ValueError(f'{repo} ambiguous release tag')
    return matches[0] if matches else None


def check_target(repo, tag, info, source):
    if (info['tag_name'] != tag or info['target_commitish'] != source
            or info['prerelease'] != ('-' in tag)):
        raise ValueError(f'{repo} release target or channel mismatch')


def check_tag(repo, tag, source):
    actual = gh('api', f'repos/{repo}/commits/{tag}', '--jq', '.sha', repo=repo).strip()
    if actual != source:
        raise ValueError(f'{repo} release tag moved')


def uploaded_assets(repo, release):
    pages = json.loads(
        gh(
            'api', '--paginate', '--slurp',
            f'repos/{repo}/releases/{release["id"]}/assets?per_page=100', repo=repo,
        )
    )
    actual = {}
    for page in pages:
        for asset in page:
            if asset.get('state') != 'uploaded':
                raise ValueError('incomplete uploaded asset: ' + asset['name'])
            if asset['name'] in actual:
                raise ValueError('duplicate uploaded asset: ' + asset['name'])
            actual[asset['name']] = (asset['size'], asset.get('digest'))
    return actual


def verify_remote(repo, tag, info, expected, draft):
    current = json.loads(gh('api', f'repos/{repo}/releases/{info["id"]}', repo=repo))
    check_target(repo, tag, current, info['target_commitish'])
    if (current['id'] != info['id'] or current['draft'] != draft or
            current['name'] != info['name'] or current['body'] != info['body']):
        raise ValueError(f'{repo} remote release metadata changed')
    check_tag(repo, tag, info['target_commitish'])
    compare_inventory(expected, uploaded_assets(repo, current), repo)


def driver_tag_source(tag):
    """驱动仓库用自身 main 建 tag：驱动二进制与应用源码无对应提交。"""
    try:
        # 先确认 tag ref 是否存在：缺失时 `git/ref/tags` 返回 404，而
        # `commits/{ref}` 对未知引用返回 422，无法用同一个条件区分。
        gh('api', f'repos/{DRIVER_REPO}/git/ref/tags/{tag}', repo=DRIVER_REPO)
        return gh(
            'api', f'repos/{DRIVER_REPO}/commits/{tag}', '--jq', '.sha', repo=DRIVER_REPO
        ).strip()
    except subprocess.CalledProcessError as error:
        if 'HTTP 404' not in (error.stderr or ''):
            raise
    source = gh('api', f'repos/{DRIVER_REPO}/commits/main', '--jq', '.sha', repo=DRIVER_REPO)
    gh(
        'api', '--method', 'POST', f'repos/{DRIVER_REPO}/git/refs',
        '-f', 'ref=refs/tags/' + tag, '-f', 'sha=' + source.strip(), repo=DRIVER_REPO,
    )
    return source.strip()


def stage(dist, repo, names, root):
    staging = root / repo.split('/')[1]
    staging.mkdir()
    # 校验和按仓库重写；硬链接会让 write_text 截断 dist 里的同一个 inode。
    for name in sorted(names - {SUMS}):
        os.link(dist / name, staging / name)
    (staging / SUMS).write_bytes(sums_bytes(inventory(staging)))
    return sorted(staging.iterdir())


def needs_upload(local, uploaded):
    """返回内容与已上传资产不一致、或尚未上传的文件名。

    两次构建的产物并不逐字节相同（ZIP 内嵌 mtime、DMG 的 UDIF 元数据、
    ad-hoc 签名都随时间变化），所以只按文件名判重会把上次运行留下的旧产物
    当成已上传，随后的校验必然失败。
    """
    return sorted(
        name for name, value in local.items()
        if uploaded.get(name) != value
    )


def create_draft(repo, tag, source, files, notes, title, expected, *, resume=False):
    """Only repair matching drafts. A public driver release is read-only on retry."""
    by_name = {path.name: path for path in files}
    info = find_release(repo, tag)
    if info is None:
        options = [
            'release', 'create', tag, '--repo', repo, '--verify-tag', '--target', source,
            '--draft', '--title', title, '--notes-file', str(notes),
        ]
        if '-' in tag:
            options.append('--prerelease')
        gh(*options, *(str(path) for path in files), repo=repo)
    else:
        check_target(repo, tag, info, source)
        if not info['draft']:
            if not resume or repo != DRIVER_REPO:
                raise ValueError(f'{repo} release already published')
            verify_remote(repo, tag, info, expected, False)
            return info
        uploaded = uploaded_assets(repo, info)
        if uploaded.keys() - expected.keys():
            raise ValueError(f'{repo} draft contains unrelated files')
        pending = needs_upload(expected, uploaded)
        for name in pending:
            if name in uploaded:
                gh('release', 'delete-asset', tag, name, '--repo', repo, '--yes', repo=repo)
        if pending:
            gh('release', 'upload', tag, '--repo', repo, *(str(by_name[name]) for name in pending), repo=repo)
        gh('release', 'edit', tag, '--repo', repo, '--title', title, '--notes-file', str(notes), repo=repo)
    info = find_release(repo, tag)
    if not info or not info['draft']:
        raise ValueError(f'{repo} expected a draft')
    check_target(repo, tag, info, source)
    if info['name'] != title or (info['body'] or '').strip() != notes.read_text(encoding='utf-8').strip():
        raise ValueError(f'{repo} incorrect release title or notes')
    verify_remote(repo, tag, info, expected, True)
    print(f'Verified draft: {repo} {info["html_url"]}')
    return info


def publish_draft(repo, tag, info, expected):
    if info['draft']:
        verify_remote(repo, tag, info, expected, True)
        options = ['release', 'edit', tag, '--repo', repo, '--draft=false']
        options += ['--latest=false'] if '-' in tag else ['--latest']
        gh(*options, repo=repo)
    verify_remote(repo, tag, info, expected, False)
    print(f'Published: {info["html_url"]}')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--version', required=True)
    parser.add_argument('--tag', required=True)
    parser.add_argument('--source', required=True)
    parser.add_argument('--dist', type=Path, default=Path('dist'))
    parser.add_argument('--publish', default='false', choices=('true', 'false'))
    parser.add_argument('--audit-only', action='store_true', help='full GA checks without any GitHub operations')
    parser.add_argument('--evidence', type=Path, default=Path('qualification'))
    args = parser.parse_args()
    version = version_text(args.version)
    publish = args.publish == 'true' or args.audit_only

    workflow = Path(__file__).resolve().parent.parent / '.github/workflows/release.yml'
    check_workflow_matrix(workflow.read_text())
    if args.tag != 'v' + version:
        raise ValueError('release tag and version differ')
    frozen = check_inventory(args.dist)
    plan = classify(args.dist, version, public=publish)
    check_build(args.dist, version, args.source)
    all_names = plan[APP_REPO] | plan[DRIVER_REPO]
    actual = set(frozen)
    unexpected = actual - all_names
    missing = all_names - actual
    if unexpected or missing:
        raise ValueError(
            f'unexpected or missing release files; unexpected={sorted(unexpected)} '
            f'missing={sorted(missing)}'
        )
    if publish:
        require_newer(version)
        require_native_checks(args.dist, args.evidence, version, args.source)
        require_soak(args.evidence / SOAK_LOG, identity(args.dist, version, args.source, args.evidence))
        root = Path(__file__).resolve().parent.parent
        # Recheck the final staged bytes using the same verifier as the client.
        # Never forward GitHub write credentials into the build subprocess.
        env = {k: v for k, v in os.environ.items()
               if k not in ('GH_TOKEN', 'GITHUB_TOKEN', 'SUPERLINK_DRIVER_RELEASE_TOKEN',
                            'SUPERLINK_RELEASE_PRIVATE_KEY')}
        subprocess.run(['cargo', 'run', '--locked', '--manifest-path', root / 'rust/Cargo.toml',
                        '-p', 'superlink-tools', '--', 'verify-manifest', args.dist.resolve(), version],
                       env=env, timeout=900, check=True)
    # 驱动仓库需要另一个仓库的写入令牌；先失败，别等草稿建好才发现无法上传。
    if not args.audit_only and os.environ.get('CI') == 'true' and not os.environ.get('SUPERLINK_DRIVER_RELEASE_TOKEN'):
        raise ValueError('configure SUPERLINK_DRIVER_RELEASE_TOKEN for the driver repository')

    with tempfile.TemporaryDirectory(prefix='superlink-release-', dir=args.dist.parent) as temp:
        root = Path(temp)
        driver_notes = root / 'driver-notes.md'
        driver_notes.write_text(
            f'# SuperLink Driver Agents {args.tag}\n\n'
            '供 SuperLink 按需下载的数据库驱动。\n\n'
            f'应用源码：https://github.com/{APP_REPO}/commit/{args.source}\n'
            f'版本：`{args.tag}`。请通过应用中的驱动管理安装。\n'
        )
        driver_files = stage(args.dist, DRIVER_REPO, plan[DRIVER_REPO], root)
        app_files = stage(args.dist, APP_REPO, plan[APP_REPO], root)
        drivers = check_staging(driver_files[0].parent, plan[DRIVER_REPO], frozen)
        apps = check_staging(app_files[0].parent, plan[APP_REPO], frozen)
        if args.audit_only:
            print(f'GA local checks passed: {len(apps)} application and {len(drivers)} driver files')
            return
        check_tag(APP_REPO, args.tag, args.source)
        existing = find_release(APP_REPO, args.tag)
        if existing:
            check_target(APP_REPO, args.tag, existing, args.source)
            if not existing['draft']:
                raise ValueError('application release already published')
        driver_info = create_draft(
            DRIVER_REPO, args.tag, driver_tag_source(args.tag),
            driver_files, driver_notes, 'SuperLink Driver Agents ' + args.tag, drivers, resume=publish,
        )
        app_info = create_draft(
            APP_REPO, args.tag, args.source,
            app_files, app_files[0].parent / NOTES, 'SuperLink ' + args.tag, apps,
        )

    # 两个草稿都复核通过后才放开；先驱动、后应用。
    if publish:
        verify_remote(APP_REPO, args.tag, app_info, apps, True)
        publish_draft(DRIVER_REPO, args.tag, driver_info, drivers)
        publish_draft(APP_REPO, args.tag, app_info, apps)
    else:
        print('Left both releases as drafts; pass --publish true to publish them.')


if __name__ == '__main__':
    main()
