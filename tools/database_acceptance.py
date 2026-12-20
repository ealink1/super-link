"""Run opt-in SuperLink database checks without touching application profiles."""
import argparse
import hashlib
import io
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import tempfile
import time
import zipfile
from decimal import Decimal

ROOT = Path(__file__).resolve().parents[1]
RUST = ROOT / 'rust'
BINARY = RUST / 'target/debug/examples' / ('database_acceptance.exe' if os.name == 'nt' else 'database_acceptance')
# D. Chen, Online Retail, UCI Machine Learning Repository, CC BY 4.0.
# https://doi.org/10.24432/C5BW33
SCHEMA = """(id INTEGER PRIMARY KEY, invoice TEXT, sku TEXT, description TEXT,
quantity INTEGER, ordered_at TEXT, price_units INTEGER, customer INTEGER, country TEXT)"""


def load_fixture(archive, path):
    import openpyxl
    with open(archive,'rb') as source:
        digest = hashlib.sha256()
        for block in iter(lambda: source.read(1024 * 1024), b''):
            digest.update(block)
    if digest.hexdigest() != 'f5385cbb54bbebf7196389109c6b0621faab0c304e3702548165e71c84aede8b':
        raise ValueError('unexpected UCI archive, check the dataset version')
    with zipfile.ZipFile(archive) as z:
        workbook = openpyxl.load_workbook(io.BytesIO(z.read('Online Retail.xlsx')),
                                          read_only=True, data_only=True)
    rows = workbook.active.iter_rows(values_only=True)
    if tuple(next(rows)) != ('InvoiceNo', 'StockCode', 'Description', 'Quantity',
                             'InvoiceDate', 'UnitPrice', 'CustomerID', 'Country'):
        raise ValueError('unexpected UCI workbook schema')

    def converted():
        for pos, (invoice, sku, label, count, ordered, price, customer, country) in enumerate(rows, 1):
            # Keep missing customer IDs, returns, repeated lines and fractional prices.
            scaled = Decimal(str(price)) * 10000
            if abs(scaled - round(scaled)) > Decimal('0.000001'):
                raise ValueError('unexpected unit price precision')
            yield (pos, str(invoice), str(sku), label, count, ordered.isoformat(),
                   round(scaled), customer, country)

    db = sqlite3.connect(path)
    try:
        with db:
            db.execute('CREATE TABLE retail ' + SCHEMA)
            db.executemany('INSERT INTO retail VALUES(?,?,?,?,?,?,?,?,?)', converted())
            if db.total_changes != 541909:
                raise ValueError('incomplete UCI workbook')
            db.execute('CREATE TABLE sample ' + SCHEMA)
            db.execute('INSERT INTO sample SELECT * FROM retail WHERE id % 251 = 1')
    finally:
        db.close()
        workbook.close()


def fixture_env(fixture):
    # Never load drivers from the installed application or inherit live DB settings.
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    drivers = Path(os.environ.get('SUPERLINK_QA_DRIVERS', ROOT / 'bin/drivers')).resolve()
    env.update(SUPERLINK_QA_RETAIL=str(fixture.resolve()), SUPERLINK_DRIVERS_DIR=str(drivers),
               SUPERLINK_DATA_ROOT=str(fixture.resolve().parent / 'workspace'))
    return env


def check_readers(env, root):
    """Fixed read-only controls and rollback/DDL fixtures, no duration loop."""
    empty = root / 'native-only'
    empty.mkdir(exist_ok=True)
    native = dict(env, SUPERLINK_DRIVERS_DIR=str(empty))
    agent = dict(env, SUPERLINK_AGENTS_ONLY='1')

    def run(route, *args):
        subprocess.run([BINARY, *args], env=route, cwd=RUST, check=True, timeout=90)

    run(native, 'server-reuse', 'setup')
    for label, route in [('native', native), ('agent', agent)]:
        print(env['SUPERLINK_QA_KIND'], label, flush=True)
        run(route, 'server-reuse', 'safety')
        run(route, 'server-display')
        run(route, 'server-reuse', 'bench')


def database(kind, fixture, probe_seconds=0, *, readers_only=False, exercise=None, pg_tls=None):
    pg = kind == 'postgres'
    image = {'postgres': 'postgres:16', 'mysql': 'mysql:8.4', 'mariadb': 'mariadb:11.4'}[kind]
    if (readers_only or exercise) and pg:
        image = 'postgres:16-alpine'
    port = '5432' if pg else '3306'
    secret = secrets.token_hex(24)
    name = 'superlink-qa-' + secrets.token_hex(6)
    variable = 'POSTGRES_PASSWORD' if pg else 'MYSQL_ROOT_PASSWORD'
    server = {'postgres': 'postgres', 'mariadb': 'mariadbd', 'mysql': 'mysqld'}[kind]
    database_env = 'POSTGRES_DB' if pg else 'MYSQL_DATABASE'
    # Pass a one-use credential through stdin. Keep it out of docker inspect and command lines.
    script = f'read -r {variable}; export {variable}; '
    if not pg:
        script += 'read -r MYSQL_PASSWORD; export MYSQL_USER=slrunner MYSQL_PASSWORD; '
    if pg_tls:
        if not pg:
            raise ValueError('TLS fixture requires postgres')
        image = 'postgres:17-alpine'
        script += ('umask 077; for f in crt key; do read -r pem; '
                   'echo "$pem" | base64 -d > /dev/shm/server.$f; done; '
                   'chown postgres /dev/shm/server.*; umask 022; ')
        server += ' -c ssl=on -c ssl_cert_file=/dev/shm/server.crt -c ssl_key_file=/dev/shm/server.key'
    script += f'exec docker-entrypoint.sh {server}'
    if subprocess.run(['docker', 'image', 'inspect', image], stdout=subprocess.DEVNULL,
                      stderr=subprocess.DEVNULL, timeout=15).returncode:
        subprocess.run(['docker', 'pull', image], check=True, timeout=1200)
    process = subprocess.Popen([
        'docker', 'run', '--rm', '-i', '--log-driver=none', '--name', name,
        '-p', f'127.0.0.1::{port}', '-e', f'{database_env}=slqa',
        '--entrypoint', '/bin/sh', image, '-ec', script,
    ], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        if not pg:
            process.stdin.write((secrets.token_hex(24) + '\n').encode())
        process.stdin.write((secret + '\n').encode())
        if pg_tls:
            import base64
            for pem in pg_tls:
                process.stdin.write(base64.b64encode(pem) + b'\n')
        process.stdin.close()
        probe = ['pg_isready', '-h', '127.0.0.1', '-U', 'postgres'] if pg else [
            'mariadb-admin' if kind == 'mariadb' else 'mysqladmin', 'ping', '-h', '127.0.0.1']
        for _ in range(180):
            if process.poll() is not None:
                raise RuntimeError(f'{kind} exited during startup')
            if subprocess.run(['docker', 'exec', name, *probe], stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, timeout=10).returncode == 0:
                break
            time.sleep(1)
        else:
            raise RuntimeError(f'{kind} startup timed out')
        address = subprocess.check_output(['docker', 'port', name, port], text=True).strip()
        if not address.startswith('127.0.0.1:'):
            raise RuntimeError('expected a loopback port')
        prefix = 'SUPERLINK_TEST_PG' if pg else 'SUPERLINK_TEST_MYSQL'
        env = fixture_env(fixture)
        env.update({'SUPERLINK_QA_PROBE_SECONDS': str(probe_seconds),
                    prefix: '1', prefix + '_PORT': address.split(':')[1],
                    prefix + '_USER': 'postgres' if pg else 'slrunner',
                    prefix + '_PASSWORD': secret, prefix + '_DB': 'slqa',
                    'SUPERLINK_QA_KIND': kind})
        test = 'passes_the_battery_on_a_live_' + ('pg' if pg else 'mysql') + '_server'
        time.sleep(2)
        print('Running', image, flush=True)
        if exercise:
            return exercise(env, fixture.parent)
        if readers_only:
            return check_readers(env, fixture.parent)
        subprocess.run([BINARY, 'server'], env=env, cwd=RUST, check=True, timeout=600 + probe_seconds)
        subprocess.run(['cargo', 'test', '--locked', '-p', 'superlink-drivers', test],
                       env=env, cwd=RUST, check=True, timeout=600)
    finally:
        subprocess.run(['docker', 'rm', '-fv', name], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=30)
        process.wait(timeout=30)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--readers-only', action='store_true',
                        help='only check disposable server readers and diagrams, without retail data or soak')
    parser.add_argument('archive', type=Path, nargs='?', help='UCI Online Retail zip')
    parser.add_argument('--seconds', type=int, default=480)
    parser.add_argument('--probe-seconds', type=int, default=0)
    parser.add_argument('--servers', nargs='*', choices=['mysql', 'postgres', 'mariadb'], default=[])
    args = parser.parse_args()
    if not args.readers_only and args.archive is None:
        parser.error('archive is required unless --readers-only is set')
    if min(args.seconds, args.probe_seconds) < 0:
        parser.error('durations must be nonnegative')
    subprocess.run(['cargo', 'build', '--locked', '-p', 'superlink-app', '--example',
                    'database_acceptance'], cwd=RUST, check=True)
    with tempfile.TemporaryDirectory(prefix='superlink-acceptance-') as directory:
        fixture = Path(directory) / 'source.db'
        if args.readers_only:
            for kind in args.servers or ['postgres', 'mysql', 'mariadb']:
                database(kind, fixture, readers_only=True)
            return
        load_fixture(args.archive, fixture)
        env = fixture_env(fixture)
        subprocess.run([BINARY, 'retail'], env=env, check=True, timeout=1800)
        for kind in args.servers:
            database(kind, fixture, args.probe_seconds)
        if args.seconds > 0:
            env.update(TMPDIR=directory, TEMP=directory, TMP=directory)
            subprocess.run([BINARY, 'soak', str(args.seconds)], env=env,
                           check=True, timeout=args.seconds + 60)


if __name__ == '__main__':
    main()
