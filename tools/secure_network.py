"""Disposable PostgreSQL 17 and SSH handshake controls. Requires Docker and asyncssh."""
import argparse
import asyncio
from datetime import datetime, timedelta, timezone
import ipaddress
from pathlib import Path
import secrets
from statistics import median
import tempfile
import time

import asyncssh
from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization as ser
from cryptography.hazmat.primitives.asymmetric import ec

from agent_probe import agent
from database_acceptance import database
from server_network import Link

HOST = '127.0.0.1'


def certificates(path):
    now = datetime.now(timezone.utc)
    authority = ec.generate_private_key(ec.SECP256R1())
    server = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, 'SuperLink QA')])

    def issue(key, ca):
        subject = name if ca else x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, HOST)])
        cert = (x509.CertificateBuilder().subject_name(subject).issuer_name(name)
                .public_key(key.public_key()).serial_number(x509.random_serial_number())
                .not_valid_before(now - timedelta(minutes=5)).not_valid_after(now + timedelta(hours=1))
                .add_extension(x509.BasicConstraints(ca, None), critical=True))
        if not ca:
            cert = cert.add_extension(x509.SubjectAlternativeName(
                [x509.IPAddress(ipaddress.ip_address(HOST))]), critical=False)
        return cert.sign(authority, hashes.SHA256()).public_bytes(ser.Encoding.PEM)

    path.write_bytes(issue(authority, True))
    return (issue(server, False), server.private_bytes(
        ser.Encoding.PEM, ser.PrivateFormat.PKCS8, ser.NoEncryption()))


def config(env):
    return dict(type='postgres', host=HOST, user='postgres', database='slqa',
                password=env['SUPERLINK_TEST_PG_PASSWORD'], port=int(env['SUPERLINK_TEST_PG_PORT']))


async def encrypted(call):
    rows = await call('query', query='SELECT ssl FROM pg_stat_ssl WHERE pid=pg_backend_pid()')
    if rows != [[True]]:
        raise RuntimeError('server did not confirm encryption')


async def checks(args, env, root):
    base = config(env)
    password = secrets.token_hex(24)
    key = asyncssh.generate_private_key('ssh-ed25519')

    class Server(asyncssh.SSHServer):
        def password_auth_supported(self):
            return True

        def validate_password(self, username, submitted):
            return username == 'qa' and secrets.compare_digest(password, submitted)

        def connection_requested(self, dest_host, dest_port, orig_host, orig_port):
            if (dest_host, dest_port) == ('wrong.invalid', base['port']):
                return self.conn.forward_connection(HOST, dest_port)
            return (dest_host, dest_port) == (HOST, base['port'])

        def connection_made(self, conn):
            self.conn = conn

    async with asyncssh.listen(HOST, 0, server_factory=Server, server_host_keys=[key]) as ssh:
        link = Link(base['port'])
        async with await asyncio.start_server(link.accept, HOST, 0) as proxy:
            port = proxy.sockets[0].getsockname()[1]
            tls = dict(base, useSSL=True, sslMode='verify-full', sslCAPath=str(root / 'ca.pem'))
            tunnel = dict(tls, useSSH=True, ssh=dict(host=HOST, port=port, user='qa',
                          password=password, hostKeyFingerprint=key.get_fingerprint()))
            direct = dict(connectionParams='sslnegotiation=direct')
            for label, cfg in [('tls', dict(tls, port=port)), ('ssh_tls', tunnel)]:
                link.port = ssh.get_port() if cfg.get('useSSH') else base['port']
                for mode in ('local', 'delay'):
                    link.mode = mode
                    results = {}
                    cases = [('standard', args.agent, cfg), ('direct', args.agent, dict(cfg, **direct))]
                    if args.baseline:
                        cases.insert(0, ('before', args.baseline, cfg))
                    for i in range(args.samples):
                        for variant, binary, settings in cases[::1 if i % 2 == 0 else -1]:
                            async with agent(binary) as call:
                                start = time.perf_counter()
                                await call('connect', config=settings)
                                ms = (time.perf_counter() - start) * 1000
                                await encrypted(call)
                                results.setdefault(variant, []).append(ms)
                    print(label, mode, 'median_ms', {k: round(median(v), 2) for k, v in results.items()},
                          flush=True)
            link.mode = 'local'
            certificates(root / 'wrong.pem')
            async with agent(args.agent) as call:
                bad = dict(tunnel['ssh'], hostKeyFingerprint=asyncssh.generate_private_key(
                    'ssh-ed25519').get_fingerprint())
                for invalid in [dict(tunnel, ssh=bad), dict(tunnel, host="wrong.invalid", **direct), dict(tunnel, sslCAPath=str(root / 'wrong.pem')),
                                dict(base, **direct), dict(tls, connectionParams='sslnegotiation=bad')]:
                    await call('connect', False, config=invalid)
                await call('connect', config=dict(tunnel, **direct))
                old = await call('openSession')
                await call('exec', sessionId=old, query='BEGIN')
                await call('exec', sessionId=old, query='CREATE TEMP TABLE sl_temp(id int)')
                link.disconnect()
                await asyncio.sleep(.15)
                await call('query', False, sessionId=old, query='SELECT 1')
                await call('connect', config=tunnel)
                await encrypted(call)
                current = await call('openSession')
                await call('query', False, sessionId=old, query='SELECT 1')
                rows = await call('query', sessionId=current,
                                  query="SELECT to_regclass('pg_temp.sl_temp') IS NULL")
                if rows != [[True]]:
                    raise RuntimeError('session leaked')
            print('SSH pin, CA, negotiation and reconnect checks passed', flush=True)


async def refuse_plain(binary, env):
    async with agent(binary) as call:
        await call('connect', config=config(env))
        await call('connect', False, config=dict(config(env), sslMode='require', useSSL=True))
        await call('query', False, query='SELECT 1')
        print('plaintext downgrade rejected', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('agent', type=Path)
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--samples', type=int, choices=range(1, 10), default=3)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='sl-tls-') as folder:
        root = Path(folder)
        database('postgres', root / 'fixture', pg_tls=certificates(root / 'ca.pem'),
                 exercise=lambda env, path: asyncio.run(checks(args, env, path)))
        database('postgres', root / 'fixture',
                 exercise=lambda env, _: asyncio.run(refuse_plain(args.agent, env)))


if __name__ == '__main__':
    main()
