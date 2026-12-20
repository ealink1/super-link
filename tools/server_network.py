"""Short loopback checks against disposable SQL servers. No payload logging."""
import argparse
import asyncio
import contextlib
from functools import partial
import json
from pathlib import Path
import subprocess
import tempfile

from database_acceptance import BINARY, RUST, database


class Link:
    def __init__(self, port, *, per_connection=False, phase=0):
        self.per_connection = per_connection
        self.phase = phase
        self.port = port
        self.mode = 'local'
        self.sockets = set()
        self.tasks = set()
        self.counts = {}
        self.connections = 0

    def disconnect(self):
        for writer in tuple(self.sockets):
            writer.transport.abort()

    async def forward(self, reader, writer, direction):
        # Bound the queue and preserve order. Multiple packets may be in
        # flight together. Never delay each packet by an entire extra RTT.
        pending = asyncio.Queue(maxsize=8)
        loop = asyncio.get_running_loop()

        async def send():
            while True:
                when, data = await pending.get()
                if not data:
                    return
                await asyncio.sleep(max(0, when - loop.time()))
                writer.write(data)
                await writer.drain()

        async def receive():
            due = 0
            sequence = 0
            while True:
                data = await reader.read(16384)
                if not data:
                    await pending.put((0, b''))
                    return
                stats = self.counts.setdefault(self.mode, [0, 0, 0, 0])
                stats[direction] += 1
                stats[2 + direction] += len(data)
                if self.mode == 'stall' or (self.mode == 'stall_replies' and direction == 1):
                    continue
                now = loop.time()
                if self.mode == 'weak':
                    # Repeatable jitter and retransmission-like head-of-line
                    # stalls. No bytes removed from the TCP stream.
                    # Isolate user reads from changes in catalog traffic
                    # when comparing two versions at the same jitter phase.
                    sequence += 1
                    n = self.phase + (sequence if self.per_connection else stats[direction])
                    wait = (30, 45, 35, 50)[n % 4] / 1000
                    due = max(due, now + wait) + len(data) / 524288
                    if n % 9 == 0:
                        due += .09
                else:
                    due = now + (.020 if self.mode == 'delay' else 0)
                await pending.put((due, data))

        await pair(send(), receive(), first=False)

    async def accept(self, reader, writer):
        task = asyncio.current_task()
        self.tasks.add(task)
        self.sockets.add(writer)
        self.connections += 1
        remote = None
        try:
            src, remote = await asyncio.open_connection('127.0.0.1', self.port)
            self.sockets.add(remote)
            await pair(self.forward(reader, remote, 0), self.forward(src, writer, 1))
        except OSError:
            pass
        finally:
            for stream in [writer, remote]:
                if stream:
                    self.sockets.discard(stream)
                    stream.close()
            self.tasks.discard(task)


async def pair(a, b, first=True):
    tasks = [asyncio.create_task(f) for f in (a, b)]
    try:
        done, _ = await asyncio.wait(tasks, return_when=(
            asyncio.FIRST_COMPLETED if first else asyncio.FIRST_EXCEPTION))
        for task in done:
            task.result()
    finally:
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)


async def measure(env, binary=BINARY, *, per_connection=False, phase=0):
    key = 'SUPERLINK_TEST_PG_PORT' if env['SUPERLINK_QA_KIND'] == 'postgres' else 'SUPERLINK_TEST_MYSQL_PORT'
    link = Link(int(env[key]), per_connection=per_connection, phase=phase)
    server = await asyncio.start_server(link.accept, '127.0.0.1', 0)
    port = server.sockets[0].getsockname()[1]
    modes = ['local', 'delay', 'weak', 'disconnect', 'stall', 'restore']
    async with server:
        proc = await asyncio.create_subprocess_exec(
            str(binary), 'server-network', env=dict(env, SUPERLINK_QA_LINK_PORT=str(port)),
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE, cwd=RUST)
        try:
            for expected in modes:
                action = (await asyncio.wait_for(proc.stdout.readline(), 25)).decode().strip()
                if action != expected:
                    raise RuntimeError('network check failed before ' + expected)
                if action == 'disconnect':
                    if not link.sockets:
                        raise RuntimeError('no idle sockets to disconnect')
                    link.disconnect()
                    await asyncio.sleep(.08)
                link.mode = action
                proc.stdin.write(b'ok\n')
                await proc.stdin.drain()
            result = json.loads(await asyncio.wait_for(proc.stdout.readline(), 15))
            if await asyncio.wait_for(proc.wait(), 5):
                raise RuntimeError('network checks failed')
            if not all(min(link.counts[m][:2]) > 0 for m in ['delay', 'weak', 'disconnect', 'restore']):
                raise RuntimeError('link was bypassed')
            if link.counts['stall'][0] == 0:
                raise RuntimeError('no traffic interrupted')
            return dict(result, traffic=link.counts, connections=link.connections)
        finally:
            server.close()
            if proc.returncode is None:
                with contextlib.suppress(ProcessLookupError):
                    proc.kill()
                await proc.wait()
            link.disconnect()
            if link.tasks:
                await asyncio.gather(*link.tasks, return_exceptions=True)


def setup(env, root, binary=BINARY):
    empty = root / 'native'
    empty.mkdir(parents=True, exist_ok=True)
    subprocess.run([binary, 'server-reuse', 'setup'], cwd=RUST,
                   env=dict(env, SUPERLINK_DRIVERS_DIR=str(empty)), check=True, timeout=60)


def exercise(env, root, *, per_connection=False, phase=0, agent=False, bound=False, prepared=False):
    if not prepared:
        setup(env, root)
    if agent:
        env = dict(env, SUPERLINK_AGENTS_ONLY='1')
    if bound:
        env = dict(env, SUPERLINK_QA_BOUND='1')
    result = asyncio.run(measure(env, per_connection=per_connection, phase=phase))
    traffic = result.pop('traffic')
    connections = result.pop('connections')
    print(json.dumps(dict(kind=env['SUPERLINK_QA_KIND'], agent=agent, bound=bound, per_connection=per_connection, phase=phase,
                          microseconds=result, traffic=traffic, connections=connections)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--agent', action='store_true', help='force the standalone agent')
    parser.add_argument('--bound', action='store_true', help='use MySQL/MariaDB positional binding')
    parser.add_argument('--per-connection', action='store_true',
                        help='restart the weak-link jitter sequence on each connection')
    parser.add_argument('--phase', type=int, default=0, choices=range(36), metavar='0..35',
                        help='shift the weak-link jitter and stall cycle by this many blocks')
    parser.add_argument('servers', nargs='*')
    args = parser.parse_args()
    if args.bound and not args.servers:
        args.servers = ['mysql', 'mariadb']
    if args.bound and 'postgres' in args.servers:
        parser.error('--bound requires mysql or mariadb')
    if set(args.servers) - {'postgres', 'mysql', 'mariadb'}:
        parser.error('expected postgres, mysql or mariadb')
    subprocess.run(['cargo', 'build', '--locked', '-p', 'superlink-app', '--example',
                    'database_acceptance'], cwd=RUST, check=True)
    with tempfile.TemporaryDirectory(prefix='sl-net-') as root:
        for kind in args.servers or ['postgres', 'mysql', 'mariadb']:
            database(kind, Path(root) / 'fixture',
                     exercise=partial(exercise, per_connection=args.per_connection, phase=args.phase,
                                      agent=args.agent, bound=args.bound))


if __name__ == '__main__':
    main()
