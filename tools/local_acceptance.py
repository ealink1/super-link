"""Offline macOS acceptance with isolated debug drivers. Never starts a GA soak."""
from concurrent.futures import ThreadPoolExecutor, as_completed
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from database_acceptance import ROOT, RUST
from dev_run import prepare_drivers
from release_platforms import DRIVERS, agent_build_args


def run_checks(env):
    python = sys.executable
    cargo = ['cargo', 'test', '--locked', '--manifest-path', str(RUST / 'Cargo.toml')]
    # Only run tests with local fixtures. The live SSH test requires an explicit server.
    checks = {
        'driver integration': [*cargo, '-p', 'superlink-app', '--lib', '--', '--ignored',
                               'database_export::tests::real_driver_', 'postgres_handshake_and_catalog'],
        'local terminal': [*cargo, '-p', 'superlink-terminal', '--lib', '--', '--ignored',
                           'local_shell_echoes_and_closes_with_eof'],
        'worker suspension': [python, 'tools/p0_suspend.py'],
        'large database': [python, 'tools/beta_acceptance.py', 'scale'],
        'package and migrations': [python, 'tools/rc3_acceptance.py'],
        'workspace recovery': [python, 'tools/rc3_workspace.py'],
        'DuckDB': [python, 'tools/beta_acceptance.py', 'duckdb'],
    }
    failed = []
    with ThreadPoolExecutor(max_workers=3) as workers:
        work = {workers.submit(subprocess.run, cmd, cwd=ROOT, env=env, check=True): name
                for name, cmd in checks.items()}
        for future in as_completed(work):
            name = work[future]
            try:
                future.result()
                print('PASS', name, flush=True)
            except (OSError, subprocess.CalledProcessError):
                failed.append(name)
                print('FAIL', name, file=sys.stderr, flush=True)
    if failed:
        raise SystemExit('Failed local checks: ' + ', '.join(sorted(failed)))


def main():
    if sys.platform != 'darwin' or not __debug__ or os.geteuid() == 0:
        raise SystemExit('Requires non-root macOS with assertions, local historical tags and psutil')
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    env.update(SHELL='/bin/sh', CARGO_TARGET_DIR=str(RUST / 'target'))
    build = ['cargo', 'build', '--locked', '-j', '2']
    subprocess.run([*build, '-p', 'superlink', '-p', 'superlink-update-helper',
                    *agent_build_args(DRIVERS)], cwd=RUST, env=env, check=True)
    subprocess.run([*build, '-p', 'superlink-app', '--example', 'database_acceptance'],
                   cwd=RUST, env=env, check=True)
    with tempfile.TemporaryDirectory(prefix='superlink-local-') as temp:
        root = Path(temp).resolve()
        drivers = root / 'drivers'
        prepare_drivers(RUST / 'target/debug/superlink-driver-agent', drivers, RUST / 'target/debug/superlink-sql-agent',
                        RUST / 'target/debug/superlink-service-agent')
        env.update(SUPERLINK_TEST_DRIVERS_DIR=str(drivers), SUPERLINK_QA_DRIVERS=str(drivers),
                   SUPERLINK_DATA_ROOT=str(root / 'data'))
        run_checks(env)


if __name__ == '__main__':
    main()
