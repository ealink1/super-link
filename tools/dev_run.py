#!/usr/bin/env python3
"""Build/restart the repository's application using an isolated development workspace by default."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import tempfile
import tomllib
import os
from pathlib import Path
import plistlib
import signal
import platform
import time
import shutil
import subprocess
import json
from release_platforms import DRIVERS, agent_build_args, agent_package, digest, platform_drivers

ROOT = Path(__file__).resolve().parent.parent
DEV = ROOT / 'bin' / 'dev'


def owned_children(root_pid):
    """Record descendants before shutdown, including start times against PID reuse."""
    rows = {}
    for line in subprocess.check_output(['ps', '-axo', 'pid=,ppid=,lstart='], text=True).splitlines():
        parts = line.split(maxsplit=2)
        if len(parts) == 3:
            rows[int(parts[0])] = (int(parts[1]), parts[2])
    pending, found = [root_pid], {}
    while pending:
        parent = pending.pop()
        for pid, (owner, started) in rows.items():
            if owner == parent and pid not in found:
                found[pid] = started
                pending.append(pid)
    return found


def release_children(children):
    """Release only the previously verified development process's descendants."""
    def unchanged(pid, started):
        probe = subprocess.run(['ps', '-p', str(pid), '-o', 'lstart=,stat='], text=True, capture_output=True)
        text = probe.stdout.strip()
        return probe.returncode == 0 and text.startswith(started) and 'Z' not in text[len(started):]

    for sig, rounds in [(signal.SIGTERM, 40), (signal.SIGKILL, 1)]:
        for pid, started in children.items():
            if unchanged(pid, started):
                try:
                    os.kill(pid, sig)
                except ProcessLookupError:
                    pass
        for _ in range(rounds):
            if not any(unchanged(pid, started) for pid, started in children.items()):
                return
            time.sleep(0.05)


def probe_driver(path, kind, checksum):
    probe = subprocess.run([str(path)], input='{"id":1,"method":"metadata"}\n',
                           text=True, capture_output=True, check=True, timeout=15)
    meta = json.loads(probe.stdout)['data']
    if (meta.get('implementation') != 'rust' or meta.get('driverType') != kind
            or meta.get('protocolSchema') != 'json-lines-v3-rust' or not meta.get('agentRevision')):
        raise RuntimeError(f'{kind} development driver identity/protocol mismatch')
    return dict(type=kind, sha256=checksum, revision=meta['agentRevision'],
                protocol=meta['protocolSchema'], source='application-bundle')


def prepare_drivers(agent, agents, sql_agent=None, service_agent=None):
    system = {'Darwin': 'darwin', 'Windows': 'windows', 'Linux': 'linux'}[platform.system()]
    arch = {'arm64': 'arm64', 'aarch64': 'arm64', 'x86_64': 'amd64', 'amd64': 'amd64'}[platform.machine().lower()]
    kinds = platform_drivers(system, arch)
    packages = {name: agent.with_name(name + agent.suffix) for name in map(agent_package, kinds)}
    packages['superlink-driver-agent'] = agent
    packages['superlink-sql-agent'] = sql_agent or agent
    if service_agent:
        packages['superlink-service-agent'] = service_agent
    sources = set(packages.values())
    checksums = {src: digest(src) for src in sources}
    agents.mkdir(parents=True, exist_ok=True)
    # Preserve working drivers while validating a new build. Probe even reused
    # hard links because the filename selects the actual runtime driver.
    with tempfile.TemporaryDirectory(dir=agents, prefix='.dev-') as directory:
        stage = Path(directory)

        def prepare(kind):
            source = packages[agent_package(kind)]
            checksum = checksums[source]
            name = kind + '-driver-agent' + agent.suffix
            current = agents / name
            if not current.is_symlink() and current.is_file() and source.samefile(current):
                return probe_driver(current, kind, checksum)
            candidate = stage / name
            try:
                os.link(source, candidate)
            except OSError:
                shutil.copy2(source, candidate)
            return probe_driver(candidate, kind, checksum)

        # Many names are hard links to one executable. Avoid concurrent cold
        # launches of the same image while keeping independent SDKs parallel.
        groups = {}
        for kind in kinds:
            groups.setdefault(packages[agent_package(kind)], []).append(kind)

        def probe_group(names):
            return [(kind, prepare(kind)) for kind in names]

        with ThreadPoolExecutor(max_workers=4) as workers:
            verified = dict(item for group in workers.map(probe_group, groups.values()) for item in group)
        records = [verified[kind] for kind in kinds]
        manifest = dict(schema=1, os=system, arch=arch, drivers=records)
        for candidate in stage.iterdir():
            candidate.replace(agents / candidate.name)
        output = stage / 'bundle.json'
        output.write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
        output.replace(agents / output.name)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--no-build', action='store_true')
    # 工作区进程锁是按数据目录加的，共用目录时开发版和已安装版只能开一个。
    # 默认隔离，让两者可以同时运行；确需读写同一份数据时才显式共用。
    parser.add_argument('--shared-data', action='store_true',
                        help='use the installed application workspace instead of bin/dev/data')
    args = parser.parse_args()
    if not args.no_build:
        subprocess.run(['cargo', 'build', '--locked', '--manifest-path', str(ROOT / 'rust/Cargo.toml'),
                        '-p', 'superlink', *agent_build_args(DRIVERS), '-j', '2'], cwd=ROOT, check=True)
        agent = ROOT / 'rust/target/debug' / ('superlink-driver-agent.exe' if os.name == 'nt' else 'superlink-driver-agent')
        prepare_drivers(agent, ROOT / 'bin/drivers', agent.with_name('superlink-sql-agent' + agent.suffix),
                        agent.with_name('superlink-service-agent' + agent.suffix))
    source = ROOT / 'rust/target/debug' / ('superlink.exe' if os.name == 'nt' else 'superlink')
    DEV.mkdir(parents=True, exist_ok=True)
    executable = source
    if platform.system() == 'Darwin':
        bundle = DEV / 'SuperLink.app' / 'Contents'
        (bundle / 'MacOS').mkdir(parents=True, exist_ok=True)
        executable = bundle / 'MacOS/superlink'
        plist = {'CFBundleIdentifier': 'io.github.ealink1.superlink.development',
                 'CFBundleName': 'SuperLink', 'CFBundleDisplayName': 'SuperLink',
                 'CFBundleExecutable': 'superlink', 'CFBundlePackageType': 'APPL',
                 'CFBundleShortVersionString': tomllib.loads(
                     (ROOT / 'rust/Cargo.toml').read_text(encoding='utf-8'))['workspace']['package']['version'],
                 'NSHighResolutionCapable': True}
        (bundle / 'Info.plist').write_bytes(plistlib.dumps(plist))
    pid_file = DEV / 'superlink.pid'
    if pid_file.exists():
        try:
            pid = int(pid_file.read_text())
            command = subprocess.check_output(['ps', '-p', str(pid), '-o', 'command='], text=True).strip()
            if command == str(executable):
                children = owned_children(pid)
                os.kill(pid, signal.SIGTERM)
                for _ in range(100):
                    try:
                        os.kill(pid, 0)
                    except ProcessLookupError:
                        break
                    time.sleep(0.05)
                else:
                    raise RuntimeError("owned development process did not stop; leaving executable intact")
                release_children(children)
        except (ValueError, ProcessLookupError, subprocess.CalledProcessError):
            pass
    if executable != source:
        shutil.copy2(source, executable)
    environment = os.environ.copy()
    if not args.shared_data:
        environment['SUPERLINK_DATA_ROOT'] = str(DEV / 'data')
    environment['SUPERLINK_DRIVERS_DIR'] = str(ROOT / 'bin/drivers')
    with (DEV / 'superlink.log').open('ab') as log:
        process = subprocess.Popen([str(executable)], cwd=ROOT, env=environment,
                                   stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                                   start_new_session=True)
    # Observe initial rendering as well as workspace lock acquisition: a GPUI
    # render panic can happen several seconds after the process is spawned.
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass
    else:
        raise RuntimeError(
            f'开发版未能启动，请检查 {DEV / "superlink.log"}；'
            '若提示工作区已被占用，说明另一个开发版仍在运行'
        )
    pid_file.write_text(str(process.pid))
    workspace = environment.get('SUPERLINK_DATA_ROOT', '系统默认 SuperLink 工作区')
    print(f'SuperLink development PID {process.pid}; workspace {workspace}')


if __name__ == '__main__':
    main()
