"""Run native clients against loopback-only disposable databases, without a soak."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

from database_acceptance import BINARY, RUST, database
from dev_run import probe_driver
from release_platforms import SQL_DRIVERS, digest
from server_network import exercise, setup


def stage(agent, folder):
    folder.mkdir()
    records = []
    checksum = digest(agent)
    for kind in sorted(SQL_DRIVERS):
        target = folder / (kind + '-driver-agent' + agent.suffix)
        shutil.copy2(agent, target)
        records.append(probe_driver(target, kind, checksum))
    system = {'Windows': 'windows', 'Darwin': 'darwin', 'Linux': 'linux'}[platform.system()]
    arch = {'amd64': 'amd64', 'x86_64': 'amd64', 'arm64': 'arm64',
            'aarch64': 'arm64'}[platform.machine().lower()]
    bundle = dict(schema=1, os=system, arch=arch, drivers=records)
    (folder / 'bundle.json').write_text(json.dumps(bundle), encoding='utf-8')
    print(json.dumps(dict(os=system, arch=arch, sha256=checksum)), flush=True)


def matrix(env, root):
    setup(env, root)
    pg = env['SUPERLINK_QA_KIND'] == 'postgres'
    # PostgreSQL requests with deadlines use the standalone client.
    for agent in ([True] if pg else [False, True]):
        route = dict(env, SUPERLINK_AGENTS_ONLY='1') if agent else dict(
            env, SUPERLINK_DRIVERS_DIR=str(root / 'native'))
        subprocess.run([BINARY, 'server-reuse', 'safety'], cwd=RUST, env=route,
                       check=True, timeout=120)
        for bound in ([False] if pg else [False, True]):
            exercise(route, root, agent=agent, bound=bound, per_connection=True, prepared=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--windows', action='store_true', help='require native Windows executables')
    args = parser.parse_args()
    if args.windows and (os.name != 'nt' or platform.system() != 'Windows'):
        parser.error('native Windows Python, Cargo and Winsock are required')
    docker = subprocess.check_output(['docker', 'info', '--format', '{{.OSType}}'],
                                     text=True, timeout=20).strip()
    if docker != 'linux':
        parser.error('Docker must be running Linux containers on this machine')
    for package, target in [('superlink-sql-agent', []),
                            ('superlink-app', ['--example', 'database_acceptance'])]:
        subprocess.run(['cargo', 'build', '--locked', '-p', package, *target], cwd=RUST, check=True)
    agent = RUST / 'target/debug' / ('superlink-sql-agent' + BINARY.suffix)
    if args.windows:
        for binary in [agent, BINARY]:
            with binary.open('rb') as f:
                if binary.suffix != '.exe' or f.read(2) != b'MZ':
                    raise RuntimeError('expected Windows executable')
    with tempfile.TemporaryDirectory(prefix='sl-matrix-') as temp:
        root = Path(temp)
        stage(agent, root / 'drivers')
        for kind in ('postgres', 'mysql', 'mariadb'):
            def run(env, folder):
                matrix(dict(env, SUPERLINK_DRIVERS_DIR=str(root / 'drivers')), folder)
            database(kind, root / kind / 'fixture', exercise=run)


if __name__ == '__main__':
    main()
