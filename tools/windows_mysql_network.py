"""Run on an isolated Windows worker with MySQL 8 binaries, never its installed service."""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time

from database_acceptance import RUST, fixture_env
from network_matrix import matrix, stage


def run(folder, root):
    data = root / 'cluster'
    pipe = 'sl' + secrets.token_hex(16)
    admin = 'Aa1!' + secrets.token_hex(20)
    password = 'Bb2!' + secrets.token_hex(20)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith('MYSQL')}
    env['MYSQL_TEST_LOGIN_FILE'] = str(root / 'unused-login-file')
    io = dict(cwd=root, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # Own the server itself. Terminating the Windows restart monitor alone
    # would leave mysqld holding the temporary InnoDB files open.
    server = [folder / 'mysqld.exe', '--no-defaults', '--no-monitor', f'--basedir={folder.parent}',
              f'--datadir={data}', '--console', '--skip-log-bin']
    subprocess.run([*server, '--initialize-insecure'], env=env, check=True, timeout=120, **io)
    # During bootstrap only the unique named pipe exists. No passwordless TCP listener.
    # After ALTER USER, a fresh named-pipe connection needs full
    # caching_sha2_password authentication. Pin this fixture's local key.
    client = [folder / 'mysql.exe', '--no-defaults', '--protocol=PIPE', f'--socket={pipe}',
              f'--server-public-key-path={data / "public_key.pem"}',
              '--user=root', '--connect-timeout=2', '--batch']

    def sql(statement, authenticated):
        return subprocess.run(client, input=statement, text=True, timeout=15,
                              env=dict(env, MYSQL_PWD=admin) if authenticated else env, **io)

    @contextmanager
    def instance(*options, authenticated):
        proc = subprocess.Popen([*server, '--mysqlx=OFF', '--named-pipe', f'--socket={pipe}',
                                 '--skip-name-resolve', *options], env=env, **io)
        try:
            deadline = time.monotonic() + 90
            while proc.poll() is None and time.monotonic() < deadline:
                if sql('SELECT 1;', authenticated).returncode == 0:
                    break
                time.sleep(.5)
            else:
                raise RuntimeError('private MySQL did not become ready')
            yield
            sql('SHUTDOWN;', True).check_returncode()
            if proc.wait(timeout=45):
                raise RuntimeError('private MySQL exited abnormally')
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=15)

    with instance('--skip-networking', authenticated=False):
        sql(f"ALTER USER 'root'@'localhost' IDENTIFIED BY '{admin}';\n"
            "CREATE DATABASE slqa;\n"
            f"CREATE USER 'slrunner'@'127.0.0.1' IDENTIFIED BY '{password}';\n"
            "GRANT ALL ON slqa.* TO 'slrunner'@'127.0.0.1';\n", False).check_returncode()
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = str(sock.getsockname()[1])
    with instance('--bind-address=127.0.0.1', '--port=' + port, authenticated=True):
        stage(RUST / 'target/debug/superlink-sql-agent.exe', root / 'drivers')
        config = fixture_env(root / 'fixture')
        config.update(SUPERLINK_QA_KIND='mysql', SUPERLINK_TEST_MYSQL_PORT=port,
                      SUPERLINK_TEST_MYSQL_USER='slrunner', SUPERLINK_TEST_MYSQL_PASSWORD=password,
                      SUPERLINK_DRIVERS_DIR=str(root / 'drivers'))
        matrix(config, root)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mysql_bin', type=Path)
    args = parser.parse_args()
    if os.name != 'nt':
        parser.error('native Windows Python required')
    with tempfile.TemporaryDirectory(prefix='sl-my-') as folder:
        run(args.mysql_bin.resolve(), Path(folder))
