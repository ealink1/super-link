"""Suspend only a disposable transaction worker. Never suspend the host."""
import os
import selectors
import signal
import subprocess
import time

from database_acceptance import BINARY, ROOT


def main():
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    env['SUPERLINK_DRIVERS_DIR'] = os.getenv('SUPERLINK_QA_DRIVERS', str(ROOT / 'bin/drivers'))
    with subprocess.Popen([BINARY, 'suspend'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          env=env) as proc:
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(proc.stdout, selectors.EVENT_READ)
                if not selector.select(30) or proc.stdout.readline() != b'ready\n':
                    raise RuntimeError('worker not ready')
            proc.send_signal(signal.SIGSTOP)
            try:
                if not os.WIFSTOPPED(os.waitpid(proc.pid, os.WUNTRACED)[1]):
                    raise RuntimeError('suspend failed')
                print('worker stopped for 185 seconds', flush=True)
                time.sleep(185)
                proc.stdin.write(b'resume\n')
                proc.stdin.flush()
            finally:
                proc.send_signal(signal.SIGCONT)
            if proc.wait(timeout=15) or proc.stdout.readline() != b'suspend passed\n':
                raise RuntimeError('resume failed')
            print('suspend passed')
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()


if __name__ == '__main__':
    main()
