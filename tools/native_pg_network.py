"""Short native CI check with a private local PostgreSQL cluster, no Docker or installed data."""
import argparse
import csv
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import tempfile

from database_acceptance import BINARY, RUST, fixture_env
from network_matrix import matrix, stage


def prepare_windows_cluster(data):
    # initdb drops administrator privileges. Grant the actual runner SID
    # access to a new, empty data directory, never to the shared TEMP tree.
    data.mkdir(mode=0o700)
    identity = subprocess.check_output(['whoami.exe', '/user', '/fo', 'csv', '/nh'],
                                       timeout=10).decode('ascii', errors='replace')
    sid = next(csv.reader(identity.splitlines()))[-1]
    if not re.fullmatch(r'S-1-(?:[0-9]+-)+[0-9]+', sid):
        raise RuntimeError('Cannot identify the Windows test account')
    subprocess.run(['icacls.exe', data, '/inheritance:r', '/grant:r', f'*{sid}:(OI)(CI)M'],
                   check=True, timeout=10, stdout=subprocess.DEVNULL)


def run(folder, root, exercise=matrix):
    # Resolve Windows short names before initdb starts its child processes.
    root = root.resolve(strict=True)
    data = root / 'cluster'
    if os.name == 'nt':
        prepare_windows_cluster(data)
    suffix = BINARY.suffix
    admin = 'bootstrap_' + secrets.token_hex(16)
    secret = secrets.token_hex(24)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith('PG')}
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = str(sock.getsockname()[1])

    def command(tool, *args, sql=None):
        # initdb runs before credentials are provisioned. Keep later server
        # and psql diagnostics private, especially when handling bootstrap SQL.
        subprocess.run([folder / (tool + suffix), *args], input=sql, text=True, cwd=root,
                       env=env, stdout=subprocess.DEVNULL,
                       stderr=None if tool == 'initdb' else subprocess.DEVNULL,
                       timeout=75, check=True)

    command('initdb', '-D', data, '-U', admin, '-E', 'UTF8', '--no-locale', '-A', 'trust')
    # Restrict bootstrap to one random role on loopback. Start the actual fixture
    # only after removing the bootstrap rule and requiring SCRAM.
    hba = data / 'pg_hba.conf'
    hba.write_text(f'host postgres {admin} 127.0.0.1/32 trust\n', encoding='ascii')
    with (data / 'postgresql.conf').open('a', encoding='ascii') as out:
        out.write(f"\nlisten_addresses='127.0.0.1'\nport={port}\nunix_socket_directories=''\n"
                  "password_encryption='scram-sha-256'\nlog_statement='none'\n"
                  "log_min_error_statement='panic'\n")

    def control(*args):
        command('pg_ctl', '-D', data, '-w', '-t', '45', *args)

    try:
        control('start')
        command('psql', '-X', '-w', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1',
                '-p', port, '-U', admin, '-d', 'postgres',
                sql=f"CREATE ROLE slrunner LOGIN PASSWORD '{secret}';\n"
                    "CREATE DATABASE slqa OWNER slrunner;\n")
        control('stop', '-m', 'fast')
        hba.write_text('host slqa slrunner 127.0.0.1/32 scram-sha-256\n', encoding='ascii')
        control('start')
        if exercise is matrix:
            stage(RUST / 'target/debug' / ('superlink-sql-agent' + suffix), root / 'drivers')
        config = fixture_env(root / 'fixture')
        config.update(SUPERLINK_QA_KIND='postgres', SUPERLINK_TEST_PG_PORT=port,
                      SUPERLINK_TEST_PG_USER='slrunner', SUPERLINK_TEST_PG_PASSWORD=secret,
                      SUPERLINK_DRIVERS_DIR=str(root / 'drivers'))
        exercise(config, root)
    finally:
        if (data / 'postmaster.pid').exists():
            control('stop', '-m', 'immediate')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('postgres_bin', type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='sl-pg-') as folder:
        run(args.postgres_bin.resolve(), Path(folder))
