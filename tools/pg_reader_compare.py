"""Short PostgreSQL reader comparison. Supply trusted local binaries as label=path."""
import argparse
import asyncio
from contextlib import AsyncExitStack
import hashlib
import platform
import json
from pathlib import Path
from statistics import median
import tempfile
import time

from agent_probe import agent
from native_pg_network import run
from server_network import Link


class StartupFault(Link):
    """Invalidate only the first Parse in a disposable loopback transaction."""

    async def forward(self, reader, writer, direction):
        if direction:
            return await super().forward(reader, writer, direction)

        class Input:
            async def read(_, size):
                data = await reader.read(size)
                if data and self.mode == 'fail_begin':
                    # Parse header, unnamed statement, fixed BEGIN, NUL, zero parameter types.
                    prefix = b'P' + (23).to_bytes(4, 'big') + b'\0BEGIN READ ONLY\0\0\0'
                    if len(data) < len(prefix):
                        data += await reader.readexactly(len(prefix) - len(data))
                    if not data.startswith(prefix):
                        raise RuntimeError('unexpected read-only startup frame')
                    self.mode = 'injected'
                    return data.replace(b'BEGIN READ ONLY', b'BADXX READ ONLY', 1)
                return data

        await super().forward(Input(), writer, direction)


async def guards(call, config, link, begin):
    session = await call('openSession')
    await call('exec', sessionId=session, query='CREATE SEQUENCE IF NOT EXISTS sl_guard')
    if begin == 'planReader':
        await call('exec', sessionId=session, query='BEGIN')
        for method in ('planReader', 'beginReader', 'startCatalog'):
            await call(method, False, sessionId=session)
        await call('exec', sessionId=session, query='ROLLBACK')
    await call('connect', config=config)
    session = await call('openSession')
    # nextval on a permanent sequence is prohibited in a read-only transaction
    # and survives rollback if a query ever runs unprotected.
    for mode in (['local', 'fail_begin'] if begin == 'planReader' else ['local']):
        await call(begin, sessionId=session)
        link.mode = mode
        await call('query', False, sessionId=session, query="SELECT nextval('sl_guard')")
        if begin == 'planReader':
            await call('query', False, sessionId=session, query='SELECT 1')
        if mode == 'fail_begin' and link.mode != 'injected':
            raise RuntimeError('BEGIN fault did not run')
        link.mode = 'local'
        await call('resetReader', sessionId=session)
        await call(begin, sessionId=session)
        if await call('query', sessionId=session, query='SELECT is_called FROM sl_guard') != [[False]]:
            raise RuntimeError('statement executed outside read-only protection')
        await call('resetReader', sessionId=session)
    return session


async def compare(env, binaries, samples, require_combined=False):
    link = StartupFault(int(env['SUPERLINK_TEST_PG_PORT']), per_connection=True)
    async with await asyncio.start_server(link.accept, '127.0.0.1', 0) as proxy, AsyncExitStack() as stack:
        config = dict(type='postgres', user=env['SUPERLINK_TEST_PG_USER'], database='slqa',
                      host='127.0.0.1', port=proxy.sockets[0].getsockname()[1],
                      password=env['SUPERLINK_TEST_PG_PASSWORD'])
        clients = []
        for label, path in binaries.items():
            call = await stack.enter_async_context(agent(path))
            info = await call('connect', config=config)
            begin = 'planReader' if info.get('combinedReader') else 'beginReader'
            if require_combined and begin != 'planReader':
                raise RuntimeError('combined reader capability missing')
            with path.open('rb') as stream:
                digest = hashlib.file_digest(stream, 'sha256').hexdigest()
            print(json.dumps(dict(os=platform.system(), arch=platform.machine(), label=label,
                                  sha256=digest, begin=begin)))
            session = await guards(call, config, link, begin)
            await call(begin, sessionId=session)
            await call('exec', False, sessionId=session, query='CREATE TABLE sl_blocked(i int)')
            await call('resetReader', sessionId=session)
            await call(begin, sessionId=session)
            rows = await call('query', sessionId=session,
                              query="SELECT set_config('application_name','dirty',false),pg_try_advisory_lock(822)")
            if rows != [["dirty", True]]:
                raise RuntimeError("failed to establish session state")
            await call('resetReader', sessionId=session)
            await call(begin, sessionId=session)
            rows = await call('query', sessionId=session,
                              query="SELECT current_setting('application_name') <> 'dirty',"
                                    "NOT pg_advisory_unlock(822), current_setting('transaction_read_only')='on'")
            if rows != [[True, True, True]]:
                raise RuntimeError('reader state leaked')
            await call('resetReader', sessionId=session)
            await call(begin, sessionId=session)
            await call('query', False, sessionId=session, query='SELECT 1; SELECT 2')
            await call('resetReader', sessionId=session)
            await call(begin, sessionId=session)
            await call('query', False, sessionId=session, query="SELECT 1 FROM missing_sl_relation")
            await call('resetReader', sessionId=session)
            await call(begin, sessionId=session)
            bound = await call('query', sessionId=session, args=['ok'],
                               query="SELECT $1::text, current_setting('transaction_read_only') = 'on'")
            if bound != [['ok', True]]:
                raise RuntimeError('parameterized reader fallback failed')
            await call('resetReader', sessionId=session)
            await call('beginReader', sessionId=session)
            await call('exec', sessionId=session, query='SET search_path TO "pg_catalog"')
            state = await call('query', sessionId=session,
                               query="SELECT current_schema(), current_setting('transaction_read_only')")
            if state != [['pg_catalog', 'on']]:
                raise RuntimeError('schema reader fallback failed')
            await call('resetReader', sessionId=session)
            clients.append((label, call, session, begin))
        # On CI the previous executable may be unavailable. Measure both
        # protocol paths in the same binary, with independent jitter counters.
        comparisons = clients.copy()
        if require_combined:
            for label, path in binaries.items():
                call = await stack.enter_async_context(agent(path))
                await call('connect', config=config)
                comparisons.append((label + '.serial', call, await call('openSession'), 'beginReader'))
        for mode in ('local', 'delay', 'weak'):
            link.mode = mode
            total = {client[0]: [] for client in comparisons}
            reset = {label: [] for label in total}
            for i in range(samples):
                for label, call, session, begin in comparisons[::1 if i % 2 == 0 else -1]:
                    start = time.perf_counter()
                    await call(begin, sessionId=session)
                    rows = await call('query', sessionId=session,
                                      query="SELECT current_setting('transaction_read_only') = 'on'")
                    if rows != [[True]]:
                        raise RuntimeError('unprotected read')
                    before_reset = time.perf_counter()
                    await call('resetReader', sessionId=session)
                    end = time.perf_counter()
                    total[label].append((end - start) * 1000)
                    reset[label].append((end - before_reset) * 1000)
            print(json.dumps(dict(mode=mode, samples=samples, median_ms={
                label: dict(total=round(median(total[label]), 2), reset=round(median(reset[label]), 2))
                for label in total})), flush=True)
        link.mode = 'delay'
        for label, call, session, begin in clients:
            empty = []
            for _ in range(samples):
                start = time.perf_counter()
                await call(begin, sessionId=session)
                if await call('query', sessionId=session, expected_columns=['x'], query='SELECT 1 AS x WHERE false') != []:
                    raise RuntimeError('unexpected empty query result')
                await call('resetReader', sessionId=session)
                empty.append((time.perf_counter() - start) * 1000)
            print(json.dumps(dict(mode='delay_empty', label=label, median_ms=round(median(empty), 2))))
        link.mode = 'local'
        for _, call, session, begin in clients:
            await call(begin, sessionId=session)
            await call('query', sessionId=session, query='SELECT 1')
        # Let the server receive cleanup but withhold its acknowledgments.
        # A reader must not report a clean reset just because writes succeeded.
        link.mode = 'stall_replies'
        resets = [asyncio.create_task(call('resetReader', False, sessionId=session))
                  for _, call, session, begin in clients]
        try:
            for _ in range(200):
                if min(link.counts.get('stall_replies', [0, 0])[:2]) >= len(clients):
                    break
                await asyncio.sleep(.01)
            else:
                raise RuntimeError('no in-flight cleanup response')
            if any(task.done() for task in resets):
                raise RuntimeError('reset completed before acknowledgment')
        finally:
            link.disconnect()
            await asyncio.gather(*resets)
        link.mode = 'local'
        idle = []
        for _, call, session, begin in clients:
            await call('connect', config=config)
            current = await call('openSession')
            await call('query', False, sessionId=session, query='SELECT 1')
            await call(begin, sessionId=current)
            await call('query', sessionId=current, query='SELECT 1')
            await call('resetReader', sessionId=current)
            if begin == 'planReader':
                idle.append((call, current))
        link.disconnect()
        # Allow loopback EOF to arrive while the synchronous runtime is idle.
        await asyncio.sleep(.05)
        for call, current in idle:
            await call('planReader', False, sessionId=current)
        print('read-only enforcement, aborted transaction, advisory lock and reconnect passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('postgres_bin', type=Path)
    parser.add_argument('drivers', nargs='+')
    parser.add_argument('--require-combined', action='store_true')
    parser.add_argument('--samples', type=int, choices=range(1, 10), default=5)
    args = parser.parse_args()
    paths = {}
    for item in args.drivers:
        label, sep, path = item.partition('=')
        if not sep or not label.isidentifier() or label in paths or not Path(path).is_file():
            parser.error('expected a distinct label=path for each executable')
        paths[label] = Path(path).resolve()
    with tempfile.TemporaryDirectory(prefix='sl-read-') as root:
        run(args.postgres_bin.resolve(), Path(root),
            lambda env, _: asyncio.run(compare(env, paths, args.samples, args.require_combined)))
