"""Run the SQLite transaction workload and sample resources. Requires psutil."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import selectors
import subprocess
import tempfile
import time

import psutil

from database_acceptance import BINARY, ROOT
from soak_metrics import LIMITS, Resources, Throughput


def resources(proc):
    with proc.oneshot():
        return dict(rss=proc.memory_info().rss, fds=proc.num_fds(),
                    threads=proc.num_threads(), children=len(proc.children(recursive=True)))


@contextmanager
def isolated_worker(command, env):
    # A killed Rust process cannot run TempDir::drop. Own its temp root here,
    # outside Popen, so cleanup happens only after the child has exited.
    with tempfile.TemporaryDirectory(prefix='superlink-worker-') as tmp:
        env = dict(env, TMPDIR=tmp, TMP=tmp, TEMP=tmp)
        with subprocess.Popen(command, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, bufsize=0) as child:
            try:
                yield child
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=15)


def desktop_sample():
    """Keep each development restart in its own PID segment."""
    try:
        pid = int((ROOT / 'bin/dev/superlink.pid').read_text())
        process = psutil.Process(pid)
        if Path(process.exe()).resolve().is_relative_to((ROOT / 'bin/dev').resolve()):
            return dict(pid=pid, **resources(process))
    except (OSError, ValueError, psutil.Error):
        pass
    return None


def watch(child, seconds, log, desktop, *, defer_summary=False):
    worker = psutil.Process(child.pid)
    start = time.monotonic()
    measurements = Resources(child.pid)
    rate = Throughput()
    cycles = 0
    duration = 0
    passed = False
    failures = 0
    suspended = 0
    previous_cpu = None
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        while True:
            if not selector.select(120):
                raise TimeoutError('no workload heartbeat')
            line = child.stdout.readline(512)
            if not line:
                break
            if passed:
                raise RuntimeError('unexpected data after workload completion')
            if re.fullmatch(rb'failed (line=\d+|stage=[a-z]+)\n', line):
                log.write(json.dumps(dict(failure=line.decode().strip(), wall=int(time.time()))) + '\n')
                log.flush()
                failures += 1
                continue
            gap = re.fullmatch(rb'suspend seconds=(\d+) stage=([a-z]+)\n', line)
            if gap:
                suspended += 1
                log.write(json.dumps(dict(suspend_seconds=int(gap[1]), stage=gap[2].decode(),
                                          wall=int(time.time()))) + '\n')
                log.flush()
                continue
            match = re.fullmatch(
                rb'elapsed=(\d+)s cycles=(\d+) idle_live=(true|false)'
                rb'(?: work_us=(\d+) sleep_us=(\d+) sleeps=(\d+)'
                rb'(?: stages_us=(\[\d+(?:,\d+){7}\]))?)?\n', line)
            if match:
                duration, current = map(int, match.groups()[:2])
                if current <= cycles or duration > seconds + 60:
                    raise RuntimeError('stalled workload or timeout')
                cycles = current
                try:
                    sample = resources(worker)
                except psutil.NoSuchProcess:
                    if duration >= seconds:
                        continue
                    raise
                measurements.add(duration, sample)
                row = dict(elapsed=duration, wall=int(time.time()), cycles=cycles, worker=sample)
                if match[4] is not None:
                    row['timing'] = dict(work_us=int(match[4]), sleep_us=int(match[5]), sleeps=int(match[6]))
                    if match[7] is not None:
                        row['timing']['stages_us'] = json.loads(match[7])
                    # CPU time covers all worker threads and can exceed wall time.
                    # The first sample includes startup, so only report differences.
                    try:
                        clock = worker.cpu_times()
                        cpu = round((clock.user + clock.system) * 1_000_000)
                        if previous_cpu is not None and cpu >= previous_cpu:
                            row['timing']['cpu_us'] = cpu - previous_cpu
                        previous_cpu = cpu
                    except psutil.Error:
                        previous_cpu = None
                rate.add(row)
                if callable(desktop):
                    row['desktop'] = desktop()
                elif desktop and (sample := desktop_sample()):
                    row['desktop'] = sample
                log.write(json.dumps(row) + '\n')
                log.flush()
            else:
                done = re.fullmatch(rb'soak passed: cycles=(\d+) elapsed=(\d+)s\n', line)
                if not done:
                    raise RuntimeError('unexpected workload heartbeat')
                cycles, duration = map(int, done.groups())
                passed = seconds <= duration <= seconds + 60 and cycles >= rate.cycles > 0
    code = child.wait(timeout=10)
    if code or failures or not passed:
        raise RuntimeError(f'workload did not finish cleanly, exit={code}, cycles={cycles}')
    summary = measurements.summary()
    if not summary:
        raise RuntimeError('missing workload samples')
    changes = summary['delta']
    growth = changes and any(changes[k] > upper for k, upper in LIMITS.items())
    result = dict(status='review' if growth else 'completed', cycles=cycles, seconds=duration,
                  monitor_seconds=round(time.monotonic()-start), peak=summary['peak'], delta=changes,
                  throughput=rate.summary(),
                  interrupted_cycles=suspended)
    if growth:
        raise RuntimeError('resource growth needs investigation')
    if not defer_summary:
        log.write(json.dumps(result) + '\n')
        print(json.dumps(result), flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seconds', type=int, default=8*3600)
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--desktop', action='store_true', help='sample current development PID')
    args = parser.parse_args()
    if args.seconds < 30:
        parser.error('at least 30 seconds')
    if args.desktop and desktop_sample() is None:
        parser.error('expected the development app')
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    env['SUPERLINK_DRIVERS_DIR'] = str(ROOT / 'bin/drivers')
    with args.log.open('x', encoding='utf-8') as log, isolated_worker(
            [BINARY, 'soak', str(args.seconds)], env) as child:
        try:
            log.write(json.dumps(dict(pid=child.pid, start=int(time.time()), seconds=args.seconds)) + '\n')
            log.flush()
            watch(child, args.seconds, log, args.desktop)
        except BaseException as error:
            log.write(json.dumps(dict(status='failed', error=type(error).__name__,
                                      wall=int(time.time()))) + '\n')
            log.flush()
            raise


if __name__ == '__main__':
    main()
