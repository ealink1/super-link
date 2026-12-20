"""Read-only diagnostics for P0 and GA JSONL logs. Never launches a workload."""
import argparse
from collections import deque
from datetime import datetime
import json
from pathlib import Path
from statistics import median

LIMITS = dict(rss=16 << 20, fds=2, threads=3, children=0)
WARMUP = 180
WINDOW = 10
RATE_WINDOW = 30
STAGES = ('open', 'update', 'read_before', 'finish', 'read_after', 'metrics', 'diagram', 'cancel')


class Resources:
    """One continuous process segment. Peaks include startup, deltas exclude it."""

    def __init__(self, pid):
        self.pid = pid
        self.samples = self.warm_samples = 0
        self.first = []
        self.last = deque(maxlen=WINDOW)
        self.peak = {}

    def add(self, elapsed, values):
        if not self.samples:
            self.start = elapsed
        self.end = elapsed
        self.samples += 1
        for key in LIMITS:
            value = values.get(key)
            if type(value) is not int or value < int(key in ('threads', 'rss')):
                raise ValueError('invalid resource measurement')
            self.peak[key] = max(self.peak.get(key, 0), value)
        # A new desktop PID has its own warmup, independent of worker uptime.
        if elapsed - self.start < WARMUP:
            return
        self.warm_samples += 1
        if len(self.first) < WINDOW:
            self.first.append(values)
        self.last.append(values)

    def summary(self):
        if not self.samples:
            return None
        delta = None
        if self.warm_samples >= 2 * WINDOW:
            delta = {key: median(s[key] for s in self.last) - median(s[key] for s in self.first)
                     for key in LIMITS}
        return dict(pid=self.pid, samples=self.samples, start=self.start, end=self.end,
                    peak=self.peak, delta=delta)


class Throughput:
    """Compare non-overlapping windows using completed cycles per elapsed second."""

    def __init__(self):
        self.elapsed = self.cycles = self.count = self.gaps = 0
        self.first = []
        self.last = deque(maxlen=RATE_WINDOW)

    def add(self, row):
        elapsed, cycles = row['elapsed'], row['cycles']
        if (type(elapsed) is not int or type(cycles) is not int
                or elapsed <= self.elapsed or cycles <= self.cycles):
            raise ValueError('stalled or reordered workload samples')
        timing = row.get('timing')
        if timing is not None:
            if (not isinstance(timing, dict)
                    or any(type(timing.get(k)) is not int or timing[k] < 0
                           for k in ('work_us', 'sleep_us', 'sleeps'))
                    or timing['sleeps'] != cycles - self.cycles - int(self.cycles == 0)):
                raise ValueError('invalid workload timing')
            if 'cpu_us' in timing and (type(timing['cpu_us']) is not int or timing['cpu_us'] < 0):
                raise ValueError('invalid CPU timing')
            if 'stages_us' in timing:
                stages = timing['stages_us']
                if (not isinstance(stages, list) or len(stages) != len(STAGES)
                        or any(type(v) is not int or v < 0 for v in stages)
                        or sum(stages) > timing['work_us']):
                    raise ValueError('invalid stage timing')
        interval = elapsed - self.elapsed
        self.gaps += int(interval >= 60)
        if self.elapsed >= WARMUP:
            point = (cycles - self.cycles, interval, timing)
            self.count += 1
            if len(self.first) < RATE_WINDOW:
                self.first.append(point)
            self.last.append(point)
        self.elapsed, self.cycles = elapsed, cycles

    @staticmethod
    def window(points):
        cycles = sum(p[0] for p in points)
        seconds = sum(p[1] for p in points)
        output = dict(seconds=seconds, cycles_per_second=cycles / seconds)
        timings = [p[2] for p in points]
        if all(timings):
            output['work_us_per_cycle'] = sum(t['work_us'] for t in timings) / cycles
            sleeps = sum(t['sleeps'] for t in timings)
            if sleeps:
                output['sleep_us_per_wait'] = sum(t['sleep_us'] for t in timings) / sleeps
            if all('cpu_us' in t for t in timings):
                output['cpu_us_per_cycle'] = sum(t['cpu_us'] for t in timings) / cycles
            if all('stages_us' in t for t in timings):
                output['stage_us_per_cycle'] = {
                    key: sum(t['stages_us'][i] for t in timings) / cycles
                    for i, key in enumerate(STAGES)}
        return output

    def summary(self):
        result = dict(seconds=self.elapsed, cycles=self.cycles, intervals_ge_60s=self.gaps)
        if self.count >= 2 * RATE_WINDOW:
            first, last = self.window(self.first), self.window(self.last)
            change = last['cycles_per_second'] / first['cycles_per_second'] - 1
            result.update(first=first, last=last, change_percent=change * 100)
        return result


class EventWindow:
    """Compare complete intervals within ten minutes either side of a wall time."""

    def __init__(self, center):
        self.center = center
        self.previous = None
        self.before, self.after = [], []
        self.gaps = 0

    def add(self, row):
        if 'failure' in row or 'suspend_seconds' in row:
            if 'wall' not in row or abs(row['wall'] - self.center) <= 600:
                self.gaps += 1
            self.previous = None
            return
        previous, self.previous = self.previous, row
        if previous is None:
            return
        start, end = previous['wall'] - self.center, row['wall'] - self.center
        if max(start, end) <= -600 or min(start, end) >= 600:
            return
        seconds = row['elapsed'] - previous['elapsed']
        if seconds >= 60 or end <= start or abs(end - start - seconds) > 1:
            self.gaps += 1
            return
        point = row['cycles'] - previous['cycles'], seconds, row.get('timing')
        if -600 <= start and end <= 0:
            self.before.append(point)
        elif 0 <= start and end <= 600:
            self.after.append(point)

    def summary(self):
        result = dict(wall=self.center, gaps=self.gaps, before_samples=len(self.before),
                      after_samples=len(self.after))
        if self.before and self.after and not self.gaps:
            first, last = map(Throughput.window, (self.before, self.after))
            a, b = first['cycles_per_second'], last['cycles_per_second']
            result.update(before=first, after=last, change_percent=(b / a - 1) * 100,
                          extra_us_per_cycle=1e6 / b - 1e6 / a)
        return result


def analyze(path, around=None):
    if not path.is_file() or path.stat().st_size > 4 << 20:
        raise ValueError('missing or oversized log')
    rate = Throughput()
    event = EventWindow(around) if around is not None else None
    segments = []
    desktop = result = None
    failures = interruptions = missing = 0
    with path.open(encoding='utf-8') as stream:
        header = json.loads(next(stream, '{}'))
        worker = Resources(header['pid'])
        for line in stream:
            row = json.loads(line)
            if result is not None:
                raise ValueError('unexpected record after final status')
            if 'status' in row:
                result = row
            elif 'failure' in row:
                failures += 1
            elif 'suspend_seconds' in row:
                interruptions += 1
            else:
                rate.add(row)
                worker.add(row['elapsed'], row['worker'])
                sample = row.get('desktop')
                if desktop and (not sample or desktop.pid != sample['pid']):
                    segments.append(desktop.summary())
                    desktop = None
                if sample:
                    if desktop is None:
                        desktop = Resources(sample['pid'])
                    desktop.add(row['elapsed'], sample)
                else:
                    missing += 1
            if event and 'status' not in row:
                event.add(row)
    if desktop:
        segments.append(desktop.summary())
    result = result or {}
    report = dict(recorded_status=result.get('status'), error=result.get('error'),
                  failures=failures, interruptions=interruptions, missing_desktop=missing,
                  throughput=rate.summary(), worker=worker.summary(), desktops=segments)
    if event:
        report['event'] = event.summary()
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--around', type=datetime.fromisoformat,
                        help='compare ten minutes before and after an ISO timestamp (defaults to local time)')
    parser.add_argument('logs', nargs='+', type=Path)
    args = parser.parse_args()
    for path in args.logs:
        print(json.dumps(analyze(path, args.around.timestamp() if args.around else None), indent=2))
