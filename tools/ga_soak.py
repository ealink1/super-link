"""Exercise one immutable ARM64 macOS candidate and its own SQLite agent."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import sys
import tempfile
import time

from release_platforms import digest, version_text
from verify_release import verify_zip
from soak_metrics import LIMITS, Resources, Throughput

SECONDS = 8 * 3600
NAME = 'ga-soak.jsonl'


def candidate(dist, version):
    return dist / f'SuperLink_{version_text(version)}_darwin_arm64.zip'


def identity(dist, version, source, receipts=None):
    data = dict(version=version, source=source, archive=digest(candidate(dist, version)))
    if receipts is not None:
        from freeze_trust import check_receipt
        receipt = receipts / 'qualified-darwin-arm64.json'
        try:
            check_receipt(dist, receipt, version, 'darwin', 'arm64', source)
        except ValueError as error:
            raise ValueError('GA candidate has no matching native qualification') from error
        data['native'] = digest(receipt)
    return data


def require_soak(path, expected, seconds=SECONDS):
    """Recompute the verdict from bounded samples; a summary alone cannot pass."""
    summary = inspect_soak(path, expected, seconds)
    if summary['status'] != 'completed':
        raise ValueError('incomplete candidate soak')


def inspect_soak(path, expected, seconds=SECONDS):
    """Distinguish a recent, incomplete log from a stalled one. Neither can pass."""
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 4 << 20:
        raise ValueError('missing or oversized candidate soak log')
    rate = Throughput()
    elapsed = cycles = 0
    result = None
    with path.open(encoding='utf-8') as log:
        header = json.loads(next(log, '{}'))
        if (not isinstance(header, dict) or header.get('candidate') != expected
                or type(header.get('seconds')) is not int or header['seconds'] != seconds):
            raise ValueError('wrong candidate or duration for GA soak')
        if (any(type(header.get(k)) is not int or header[k] <= 0 for k in ('desktop_pid', 'pid', 'start'))
                or header['desktop_pid'] == header['pid']):
            raise ValueError('missing process identity')
        wall = header['start']
        tracked = dict(worker=Resources(header['pid']), desktop=Resources(header['desktop_pid']))
        for line in log:
            row = json.loads(line)
            if not isinstance(row, dict) or result is not None or 'failure' in row or 'suspend_seconds' in row:
                raise ValueError('interrupted candidate soak')
            if 'status' in row:
                result = row
                continue
            if (any(not isinstance(row.get(owner), dict) for owner in ('worker', 'desktop'))
                    or any(type(row.get(k)) is not int for k in ('elapsed', 'wall', 'cycles'))
                    or not 0 < row['elapsed'] - elapsed <= 90 or not 0 < row['wall'] - wall <= 90
                    or row['cycles'] <= cycles or type(row['desktop'].get('pid')) is not int
                    or row['desktop']['pid'] != header['desktop_pid']):
                raise ValueError('stalled workload, missing sample or restarted desktop')
            elapsed, cycles, wall = row['elapsed'], row['cycles'], row['wall']
            if abs(wall - header['start'] - elapsed) > 60:
                raise ValueError('candidate clock discontinuity')
            for owner, metrics in tracked.items():
                metrics.add(elapsed, row[owner])
            rate.add(row)
    changes = {key: value.summary()['delta'] for key, value in tracked.items()} if elapsed else None
    if changes and any(delta is None for delta in changes.values()):
        changes = None
    if result and result.get('status') == 'failed' and result.get('error') == 'KeyboardInterrupt':
        return dict(status='interrupted', seconds=elapsed, cycles=cycles,
                    resource_delta=changes, throughput=rate.summary())
    if result is None:
        age = int(time.time()) - wall
        return dict(status='running' if 0 <= age <= 90 else 'stale', seconds=elapsed,
                    cycles=cycles, heartbeat_age=age, remaining=max(0, seconds-elapsed),
                    desktop_pid=header['desktop_pid'], worker_pid=header['pid'],
                    resource_delta=changes, throughput=rate.summary())
    if (result.get('status') != 'completed' or result.get('interrupted_cycles') != 0
            or any(type(result.get(k)) is not int for k in ('seconds', 'monitor_seconds', 'cycles', 'interrupted_cycles'))
            or ('native' in expected and result.get('postflight') is not True)
            or not seconds <= result['seconds'] <= seconds + 60
            or not seconds <= result['monitor_seconds'] <= seconds + 90
            or not 0 <= result['seconds'] - elapsed <= 60 or result['cycles'] < cycles or not cycles):
        raise ValueError('incomplete candidate soak')
    if seconds >= 810:
        if changes is None:
            raise ValueError('insufficient resource samples')
        for owner, change in changes.items():
            for key, limit in LIMITS.items():
                if change[key] > limit:
                    raise ValueError(f'{owner} {key} growth needs review')
    return dict(result, resource_delta=changes, throughput=rate.summary())


def execute(base, app, workload, version, seconds, log, expected):
    import psutil
    from freeze_native import running_app, EXE
    from p0_soak import isolated_worker, watch, resources
    from rc_acceptance import seed, check_state

    root = base / 'workspace'
    (root / 'updates').mkdir(parents=True)
    seed(root / 'state.db')
    env = {k: v for k, v in os.environ.items() if not k.startswith('SUPERLINK_')}
    env.update(SUPERLINK_DATA_ROOT=str(base / 'load'),
               SUPERLINK_DRIVERS_DIR=str(app / 'Contents/Resources/drivers'))
    with running_app(app, root, version) as desktop:
        process = psutil.Process(desktop.pid)

        def sample():
            if (desktop.poll() is not None or not process.is_running()
                    or Path(process.exe()).resolve() != (app / EXE).resolve()):
                raise RuntimeError('candidate desktop exited or changed')
            return dict(pid=desktop.pid, **resources(process))

        sample()
        with isolated_worker([workload, 'soak', str(seconds)], env) as child:
            header = dict(candidate=expected, seconds=seconds, start=int(time.time()),
                          desktop_pid=desktop.pid, pid=child.pid)
            log.write(json.dumps(header) + '\n')
            log.flush()
            result = watch(child, seconds, log, sample, defer_summary=True)
            sample()
    check_state(root / 'state.db', 2)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--version', required=True, type=version_text)
    parser.add_argument('--source', required=True)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument('--dist', type=Path)
    inputs.add_argument('--archive-sha256', help='local log inspection only, after the temporary ZIP was removed')
    parser.add_argument('--log', type=Path, required=True)
    parser.add_argument('--seconds', type=int, default=SECONDS)
    parser.add_argument('--official', action='store_true', help='bind the native runner receipt')
    parser.add_argument('--inspect', action='store_true', help='read the existing candidate log without launching')
    args = parser.parse_args()
    if args.archive_sha256 is not None:
        if not args.inspect or args.official or not re.fullmatch('[a-f0-9]{64}', args.archive_sha256):
            parser.error('a saved digest is only valid for non-official local inspection')
        expected = dict(version=args.version, source=args.source, archive=args.archive_sha256)
        print(json.dumps(inspect_soak(args.log, expected, args.seconds)))
        return
    dist = args.dist.resolve()
    receipts = dist if args.official else None
    expected = identity(dist, args.version, args.source, receipts)
    if args.inspect:
        print(json.dumps(inspect_soak(args.log, expected, args.seconds)))
        return
    if sys.platform != 'darwin' or platform.machine().lower() != 'arm64' or not __debug__:
        parser.error('requires native ARM64 macOS with Python assertions enabled')
    if args.seconds < 60 or args.seconds > SECONDS:
        parser.error('duration must be 60..28800 seconds')
    from database_acceptance import BINARY
    from freeze_native import extract, run

    if args.official:
        from ga_signing import require_runner
        require_runner('darwin', 'arm64')
        if args.seconds != SECONDS:
            parser.error('official soak must cover the full interval')
    archive = candidate(dist, args.version)
    verify_zip(archive, args.version, 'darwin', 'arm64')
    with args.log.open('x', encoding='utf-8') as log:
        try:
            with tempfile.TemporaryDirectory(prefix='superlink-soak-') as tmp:
                base = Path(tmp).resolve()
                app = extract(archive, base / 'application')
                run('codesign', '--verify', '--deep', '--strict', app)
                result = execute(base, app, BINARY, args.version, args.seconds, log, expected)
                if identity(dist, args.version, args.source, receipts) != expected:
                    raise ValueError('candidate archive changed')
            # A crash during desktop shutdown, state checks, or archive verification
            # must leave an incomplete log, never a releasable success record.
            log.write(json.dumps(dict(result, postflight=True)) + '\n')
        except BaseException as error:
            log.write(json.dumps(dict(status='failed', error=type(error).__name__)) + '\n')
            raise
    require_soak(args.log, expected, args.seconds)
    print(json.dumps(result), flush=True)


if __name__ == '__main__':
    main()
