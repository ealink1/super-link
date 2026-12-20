"""Bounded driver probe. Never include protocol payloads in diagnostics."""
import asyncio
from contextlib import asynccontextmanager
import json


@asynccontextmanager
async def agent(binary, kind='postgres'):
    proc = await asyncio.create_subprocess_exec(
        binary, '--driver', kind, stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
    sequence = 0

    async def call(method, success=True, *, expected_columns=None, **fields):
        nonlocal sequence
        sequence += 1
        proc.stdin.write(json.dumps(dict(id=sequence, method=method, **fields)).encode() + b'\n')
        await proc.stdin.drain()
        frame = json.loads(await asyncio.wait_for(proc.stdout.readline(), 15))
        if frame['id'] != sequence or frame['success'] != success:
            raise RuntimeError(f'unexpected {method} status at step {sequence}')
        if expected_columns is not None and frame.get('fields') != expected_columns:
            raise RuntimeError(f'unexpected column metadata at step {sequence}')
        return frame.get('data')

    try:
        if (await call('metadata'))['driverType'] != kind:
            raise RuntimeError('unexpected driver identity')
        yield call
    finally:
        proc.stdin.close()
        try:
            await asyncio.wait_for(proc.wait(), 3)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
