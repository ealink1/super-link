"""Real OpenSSH + PostgreSQL in disposable Docker networks. Requires Linux sch_netem."""
import contextlib
import json
import os
import secrets
import selectors
import subprocess
import time

from database_acceptance import BINARY, ROOT

IMAGE = 'postgres:16-alpine'
SSH = '''
read -r secret
apk add --no-cache openssh-server iproute2 >/dev/null
adduser -D qa
printf 'qa:%s\n' "$secret" | chpasswd
unset secret
ssh-keygen -q -t ed25519 -N '' -f /run/host
exec /usr/sbin/sshd -D -e -p 2222 -f /dev/null -h /run/host \
  -o PermitRootLogin=no -o AllowUsers=qa -o PasswordAuthentication=yes \
  -o AllowTcpForwarding=local -o PermitOpen=ledger:5432 -o MaxSessions=0
'''


def docker(*args, data=None, check=True):
    return subprocess.run(['docker', *args], input=data, text=True, capture_output=True,
                          check=check, timeout=120).stdout.strip()


def wait_ready(name, *args):
    for _ in range(75):
        if docker('inspect', '-f', '{{.State.Running}}', name) != 'true':
            raise RuntimeError('fixture stopped during startup')
        try:
            return docker('exec', name, *args)
        except subprocess.CalledProcessError:
            time.sleep(1)
    raise TimeoutError('service not ready')


@contextlib.contextmanager
def service(name, network, secret, command, *args):
    run = ['docker', 'run', '-i', '--rm', '--name', name, '--log-driver=none',
           '--network', network, *args, '--entrypoint', 'sh', IMAGE, '-ec', command]
    proc = subprocess.Popen(run, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL, text=True)
    try:
        proc.stdin.write(secret + '\n')
        proc.stdin.close()
        for _ in range(100):
            if proc.poll() is not None:
                raise RuntimeError('container failed')
            if docker('ps', '-q', '--filter', 'name=' + name):
                break
            time.sleep(.1)
        yield
    finally:
        docker('rm', '-fv', name, check=False)
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def exercise(pg, ssh, networks, password, ssh_secret):
    pin = wait_ready(ssh, 'ssh-keygen', '-lf', '/run/host.pub').split()[1]
    wait_ready(pg, 'pg_isready', '-h', '127.0.0.1', '-U', 'postgres')
    published = docker('port', ssh, '2222/tcp')
    host, port = published.split(':')
    if host != '127.0.0.1':
        raise RuntimeError('loopback required')
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    env.update(SUPERLINK_DRIVERS_DIR=os.environ.get('SUPERLINK_QA_DRIVERS', str(ROOT/'bin/drivers')), SUPERLINK_QA_PORT=port,
               SUPERLINK_QA_PIN=pin)
    proc = subprocess.Popen([BINARY, 'tunnel'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            env=env, text=True)
    current = 0
    def netem(*params):
        docker('exec', ssh, 'tc', 'qdisc', 'replace', 'dev', 'eth0', 'root', 'netem', *params)
    try:
        proc.stdin.write(password + '\n' + ssh_secret + '\n')
        proc.stdin.flush()
        with selectors.DefaultSelector() as selector:
            selector.register(proc.stdout, selectors.EVENT_READ)
            while selector.select(60):
                line = proc.stdout.readline()
                if not line:
                    break
                action = line.strip()
                print(action, flush=True)
                if action == 'slow':
                    netem('delay', '65ms', '15ms', 'loss', '1%')
                elif action == 'blackhole':
                    netem('loss', '100%')
                elif action == 'pause':
                    docker('pause', ssh)
                elif action == 'resume':
                    docker('unpause', ssh)
                elif action == 'up':
                    stats = json.loads(docker('exec', ssh, 'tc', '-j', '-s', 'qdisc', 'show',
                                              'dev', 'eth0'))
                    if not any(q['kind'] == 'netem' and (q.get('packets', 0) or q.get('drops', 0))
                               for q in stats):
                        raise RuntimeError('no traffic through the impaired interface')
                    docker('exec', ssh, 'tc', 'qdisc', 'del', 'dev', 'eth0', 'root')
                elif action == 'switch':
                    docker('network', 'disconnect', networks[current], pg)
                    current = 1-current
                    docker('network', 'connect', '--alias', 'ledger', networks[current], pg)
                elif action == 'stricter':
                    docker('exec', pg, 'psql', '-U', 'postgres', '-c',
                           "ALTER ROLE postgres SET idle_in_transaction_session_timeout='8s'")
                elif action == 'check':
                    start = time.monotonic()
                    while docker('exec', pg, 'psql', '-U', 'postgres', '-Atc',
                                 "select count(*) from pg_stat_activity where datname='postgres' and pid<>pg_backend_pid()") != '0':
                        if time.monotonic() - start > 190:
                            raise RuntimeError('session still active')
                        time.sleep(2)
                    print('sessions cleared after', round(time.monotonic()-start, 1), 'seconds', flush=True)
                else:
                    raise RuntimeError('unexpected fixture action')
                proc.stdin.write('ok\n')
                proc.stdin.flush()
            else:
                raise TimeoutError('tunnel workload stalled')
        if proc.wait(timeout=5):
            raise RuntimeError('SSH acceptance failed')
        print('SSH acceptance passed', flush=True)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def main():
    name = 'sl-p0-' + secrets.token_hex(5)
    pg, ssh = name+'-pg', name+'-ssh'
    networks = [name+'-a', name+'-b']
    password, ssh_secret = secrets.token_hex(24), secrets.token_hex(24)
    with contextlib.ExitStack() as cleanup:
        for network in networks:
            docker('network', 'create', network)
            cleanup.callback(docker, 'network', 'rm', network, check=False)
        cleanup.enter_context(service(pg, networks[0], password,
            'read -r POSTGRES_PASSWORD; export POSTGRES_PASSWORD; exec docker-entrypoint.sh postgres',
            '--network-alias', 'ledger'))
        cleanup.enter_context(service(ssh, networks[0], ssh_secret, SSH, '--cap-add', 'NET_ADMIN',
                                      '--tmpfs', '/run', '-p', '127.0.0.1::2222'))
        docker('network', 'connect', networks[1], ssh)
        exercise(pg, ssh, networks, password, ssh_secret)


if __name__ == '__main__':
    main()
