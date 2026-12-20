"""Check dedicated SDK entry points without touching configured profiles."""
import argparse
import asyncio
import os
from pathlib import Path
import subprocess

from agent_probe import agent
from release_platforms import agent_package


async def check(folder, kind):
    binary = folder / (agent_package(kind) + ('.exe' if os.name == 'nt' else ''))
    for other in ['postgres', 'duckdb', 'oracle', 'sqlserver', 'custom']:
        if other == kind:
            continue
        invalid = subprocess.run([binary, '--driver', other], input=b'', capture_output=True, timeout=15)
        if invalid.returncode != 1 or invalid.stdout:
            raise RuntimeError(f'{kind} unexpectedly accepted {other} or failed to start')
    async with agent(binary, kind) as call:
        if kind == 'duckdb':
            config = dict(type=kind, database=':memory:')
            await call('connect', config=config)
            sid = await call('openSession')
            await call('exec', sessionId=sid, query='CREATE TABLE t(i BIGINT PRIMARY KEY)')
            await call('exec', sessionId=sid, query='BEGIN')
            await call('exec', sessionId=sid, query='INSERT INTO t VALUES (?)', args=[7])
            await call('exec', sessionId=sid, query='ROLLBACK')
            rows = await call('query', sessionId=sid, query='SELECT count(*) FROM t')
            columns = await call('getColumns', sessionId=sid, tableName='t')
            if rows != [[0]] or columns[0]['key'] != 'PRI':
                raise RuntimeError('DuckDB transaction or catalog mismatch')
            await call('connect', config=config)
            await call('query', False, sessionId=sid, query='SELECT 1')
            await call('query', False, query='SELECT * FROM t')
        else:
            await call('connect', False, config=dict(type='sqlite', database=':memory:'))
            await call('connect', False, config=dict(type=kind, useSSH=True, ssh={}))
    print(kind, 'SDK boundaries passed', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path)
    parser.add_argument('kinds', nargs='+', choices=['duckdb', 'oracle', 'sqlserver'])
    args = parser.parse_args()
    for name in args.kinds:
        asyncio.run(check(args.folder.resolve(), name))
