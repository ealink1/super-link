"""Short, alternating DuckDB process, engine and first-query measurements."""
import argparse
import asyncio
import hashlib
import json
from pathlib import Path
import platform
from statistics import median
import tempfile
import time

from agent_probe import agent


async def sample(binary, database):
    start = time.perf_counter()
    async with agent(binary, 'duckdb') as call:
        ready = time.perf_counter()
        await call('connect', config=dict(type='duckdb', database=database))
        opened = time.perf_counter()
        if await call('query', query='SELECT 1') != [[1]]:
            raise RuntimeError('first query failed')
        done = time.perf_counter()
    return dict(process=ready-start, engine=opened-ready, query=done-opened, total=done-start)


async def verify_file(binary, database):
    config = dict(type='duckdb', database=database)
    async with agent(binary, 'duckdb') as call:
        await call('connect', config=config)
        sid = await call('openSession')
        await call('exec', sessionId=sid, query='CREATE TABLE t(i INTEGER)')
        await call('exec', sessionId=sid, query='BEGIN')
        await call('exec', sessionId=sid, query='INSERT INTO t VALUES (1)')
        await call('closeSession', sessionId=sid)
        await call('connect', config=dict(config, readOnly=True))
        await call('query', False, sessionId=sid, query='SELECT 1')
        await call('exec', False, query='INSERT INTO t VALUES (2)')
        if await call('query', query='SELECT count(*) FROM t') != [[0]]:
            raise RuntimeError('rollback or read-only protection failed')
        destination = Path(database).with_suffix('.csv')
        target = destination.as_posix().replace("'", "''")
        await call('exec', False, query=f"COPY t TO '{target}'")
        if destination.exists():
            raise RuntimeError('external write occurred during a read-only connection')
        await call('connect', False, config=dict(config, useProxy=True))
        await call('query', False, query='SELECT 1')


async def run(paths, samples, root, verify):
    for index, (label, path) in enumerate(paths.items()):
        if label in verify:
            await verify_file(path, str(root / f'guard{index}.duckdb'))
        with path.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        print(json.dumps(dict(label=label, os=platform.system(), arch=platform.machine(),
                              sha256=digest, size=path.stat().st_size, verified=label in verify)))
    for kind, database in [('memory', ':memory:'), ('file', str(root / 'probe.duckdb'))]:
        timings = {label: [] for label in paths}
        for i in range(samples + 1):
            for label in list(paths)[::1 if i % 2 else -1]:
                result = await sample(paths[label], database)
                if i:
                    timings[label].append(result)
        for label, values in timings.items():
            metrics = {k: round(1000 * median(v[k] for v in values), 2) for k in values[0]}
            print(json.dumps(dict(label=label, kind=kind, samples=samples, median_ms=metrics)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('drivers', nargs='+')
    parser.add_argument('--samples', type=int, choices=range(1, 21), default=7)
    parser.add_argument('--verify', action='append', default=[])
    args = parser.parse_args()
    binaries = {}
    for item in args.drivers:
        name, _, filename = item.partition('=')
        if not name.isidentifier() or name in binaries or not Path(filename).is_file():
            parser.error('each driver requires a distinct label=path')
        binaries[name] = Path(filename).resolve()
    if set(args.verify) - binaries.keys():
        parser.error('verification label not supplied')
    with tempfile.TemporaryDirectory(prefix='sl-duck-') as directory:
        asyncio.run(run(binaries, args.samples, Path(directory), args.verify))
