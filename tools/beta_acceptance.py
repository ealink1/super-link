"""Disposable loopback services and deterministic network faults for the Beta suite."""
import argparse
import asyncio
import contextlib
import os
import secrets
import socket
import subprocess
import time

from database_acceptance import BINARY, ROOT

DRIVERS = os.environ.get('SUPERLINK_QA_DRIVERS', str(ROOT / 'bin/drivers'))

IMAGES = {
    'redis': ('redis:7-alpine', 6379),
    'postgres': ('postgres:16-alpine', 5432),
    'mongodb': ('mongo:7', 27017),
    'clickhouse': ('clickhouse/clickhouse-server:24.8-alpine', 8123),
    'qdrant': ('qdrant/qdrant:v1.13.4', 6333),
}
HOST = '127.0.0.1'


@contextlib.contextmanager
def disposable(kind):
    image, port = IMAGES[kind]
    name = 'superlink-beta-' + secrets.token_hex(6)
    secret = ''
    args = ['docker', 'run', '--rm', '-i', '--log-driver=none', '--name', name,
            '-p', f'{HOST}::{port}']
    if kind in ('postgres', 'clickhouse'):
        secret = secrets.token_hex(24)
        variable, cmd = (('POSTGRES_PASSWORD', 'docker-entrypoint.sh postgres') if kind == 'postgres'
                         else ('CLICKHOUSE_PASSWORD', '/entrypoint.sh'))
        args.extend(['--entrypoint', '/bin/sh', image, '-ec',
                     f'read -r {variable}; export {variable}; exec {cmd}'])
    else:
        args.append(image)
    with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL) as proc:
        try:
            if secret:
                proc.stdin.write((secret + '\n').encode())
            proc.stdin.close()
            for _ in range(120):
                time.sleep(1)
                if proc.poll() is not None:
                    raise RuntimeError(f'{kind} stopped during startup')
                addr = subprocess.run(['docker', 'port', name, str(port)], capture_output=True,
                                      text=True, timeout=5).stdout.strip()
                if not addr.startswith(HOST + ':'):
                    continue
                remote = int(addr.split(':')[1])
                try:
                    with socket.create_connection((HOST, remote), timeout=1):
                        pass
                except OSError:
                    continue
                time.sleep(3)
                yield remote, secret
                return
            raise TimeoutError(f'{kind} did not start')
        finally:
            subprocess.run(['docker', 'rm', '-fv', name], stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, timeout=30)


class Link:
    def __init__(self, remote):
        self.remote = remote
        self.mode = 'up'
        self.peers = set()
        self.lost = 0

    def change(self, mode):
        if mode not in {'up', 'slow', 'stall', 'drop', 'lose_ack'}:
            raise ValueError('invalid fault')
        self.mode = mode
        if mode == 'drop':
            for writer in self.peers:
                writer.close()

    async def copy(self, reader, writer, returning=False):
        while data := await reader.read(65536):
            # INCR replies with a RESP integer. Allow connection setup and PING through.
            if returning and self.mode == 'lose_ack' and data.startswith(b':'):
                self.lost += 1
                self.mode = 'up'
                return
            if self.mode == 'slow':
                await asyncio.sleep(.08)
            if self.mode != 'stall':
                writer.write(data)
                await writer.drain()

    async def connect(self, reader, writer):
        peers = [writer]
        tasks = set()
        try:
            if self.mode == 'drop':
                return
            upstream, dest = await asyncio.wait_for(asyncio.open_connection(HOST, self.remote), 3)
            peers.append(dest)
            self.peers.update(peers)
            tasks = {asyncio.create_task(self.copy(reader, dest)),
                     asyncio.create_task(self.copy(upstream, writer, returning=True))}
            await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        except OSError:
            pass
        finally:
            for task in tasks:
                task.cancel()
            await asyncio.gather(*tasks, return_exceptions=True)
            for peer in peers:
                self.peers.discard(peer)
                peer.close()


async def check(kind, remote, secret):
    link = Link(remote)
    async with await asyncio.start_server(link.connect, HOST, 0) as server:
        env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
        env.update(SUPERLINK_QA_KIND=kind, SUPERLINK_QA_PASSWORD=secret,
                   SUPERLINK_DRIVERS_DIR=DRIVERS,
                   SUPERLINK_QA_PORT=str(server.sockets[0].getsockname()[1]))
        proc = await asyncio.create_subprocess_exec(BINARY, 'engine', env=env,
                                                    stdin=asyncio.subprocess.PIPE,
                                                    stdout=asyncio.subprocess.PIPE)
        try:
            while line := await asyncio.wait_for(proc.stdout.readline(), 60):
                if line.startswith(b'link '):
                    link.change(line.decode().split()[1])
                    proc.stdin.write(b'ok\n')
                    await proc.stdin.drain()
            if await asyncio.wait_for(proc.wait(), 5):
                raise RuntimeError(f'{kind} failed')
            if kind == 'redis' and link.lost != 1:
                raise RuntimeError('missing INCR reply fault')
            print(kind, 'passed')
        finally:
            link.change('drop')
            if proc.returncode is None:
                proc.kill()
                await proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('engine', choices=[*IMAGES, 'duckdb', 'scale'])
    kind = parser.parse_args().engine
    if kind == 'scale':
        subprocess.run([BINARY, 'scale'], check=True, timeout=1800,
                       env=dict(os.environ, SUPERLINK_DRIVERS_DIR=DRIVERS))
    elif kind == 'duckdb':
        asyncio.run(check(kind, 0, ''))
    else:
        with disposable(kind) as (port, secret):
            asyncio.run(check(kind, port, secret))


if __name__ == '__main__':
    main()
