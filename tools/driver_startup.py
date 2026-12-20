"""Measure macOS development agent startup to the first metadata response."""
import argparse
import asyncio
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

from release_platforms import DRIVERS


async def probe(agent):
    start = time.perf_counter_ns()
    proc = await asyncio.create_subprocess_exec(
        str(agent), stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
    try:
        proc.stdin.write(b'{"method":"metadata","id":1}\n')
        await proc.stdin.drain()
        response = await asyncio.wait_for(proc.stdout.readline(), 15)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        if json.loads(response)['data']['driverType'] != agent.name.removesuffix('-driver-agent'):
            raise RuntimeError('unexpected driver identity')
        proc.stdin.close()
        if await asyncio.wait_for(proc.wait(), 5):
            raise RuntimeError('agent did not exit cleanly')
        return round(elapsed, 2)
    finally:
        if proc.returncode is None:
            try:
                proc.kill()
            except ProcessLookupError:
                pass
            await proc.wait()


def measure(source, dest):
    # Change only the ad hoc identity of a private, disposable copy. Never
    # modify the build output, driver inventory, or an installed app.
    shutil.copyfile(source, dest)
    dest.chmod(0o700)
    subprocess.run(['codesign', '--force', '--sign', '-', '--identifier',
                    'local.superlink.measure.' + uuid.uuid4().hex, dest],
                   check=True, timeout=30, capture_output=True)
    return dict(bytes=dest.stat().st_size, first_ms=asyncio.run(probe(dest)),
                repeat_ms=asyncio.run(probe(dest)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('agent', type=Path, help='trusted local development agent')
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--kind', choices=DRIVERS, default='postgres')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('requires macOS codesign')
    variants = [('current', args.agent)]
    if args.baseline:
        variants.insert(0, ('baseline', args.baseline))
    for label, path in variants + variants[::-1]:
        with tempfile.TemporaryDirectory(prefix='sl-boot-') as root:
            metrics = measure(path, Path(root) / (args.kind + '-driver-agent'))
            print(json.dumps(dict(variant=label, **metrics)), flush=True)


if __name__ == '__main__':
    main()
