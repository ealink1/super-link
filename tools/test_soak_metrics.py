"""Offline log replay and subprocess cleanup. No transaction workload is started."""
from importlib.util import find_spec
import io
import json
import os
from pathlib import Path
import selectors
import sys
import tempfile
import unittest

from ga_soak import inspect_soak, require_soak
from soak_metrics import EventWindow, Resources, Throughput, analyze


class Diagnostics(unittest.TestCase):
    def test_event_excludes_the_interval_crossing_a_change(self):
        event = EventWindow(1065)
        for i, cycles in enumerate([300, 600, 900, 1150, 1390, 1630]):
            event.add(dict(wall=1000+i*30, elapsed=30+i*30, cycles=cycles))
        result = event.summary()
        self.assertEqual(result['before_samples'], 2)
        self.assertEqual(result['after_samples'], 2)
        self.assertAlmostEqual(result['change_percent'], -20)
        self.assertEqual(result['extra_us_per_cycle'], 25000)
        event.add(dict(wall=1200, elapsed=210, cycles=1870))
        self.assertEqual(event.summary()['gaps'], 1)
        self.assertNotIn('change_percent', event.summary())
        event.add(dict(wall=1201, suspend_seconds=30))
        self.assertEqual(event.summary()['gaps'], 2)

    def test_stage_and_cpu_costs_are_weighted_and_optional(self):
        first = dict(work_us=90, sleep_us=80, sleeps=1, stages_us=[10]*8, cpu_us=120)
        second = dict(work_us=50, sleep_us=80, sleeps=1, stages_us=[5]*8, cpu_us=60)
        points = [(2, 30, first), (1, 30, second)]
        result = Throughput.window(points)
        self.assertEqual(result['stage_us_per_cycle']['diagram'], 5)
        self.assertEqual(result['cpu_us_per_cycle'], 60)
        del second['cpu_us'], second['stages_us']
        self.assertNotIn('cpu_us_per_cycle', Throughput.window(points))
        self.assertNotIn('stage_us_per_cycle', Throughput.window(points))
        for changes in (dict(stages_us=[12]*8), dict(stages_us=[1]*7), dict(cpu_us=-1)):
            with self.assertRaisesRegex(ValueError, 'timing'):
                Throughput().add(dict(elapsed=30, cycles=2, timing=dict(first, **changes)))

    def test_interrupt_can_be_inspected_but_never_passes(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'result.jsonl'
            header = dict(candidate={}, pid=3, desktop_pid=4, seconds=28800, start=1200)
            values = dict(rss=5000, threads=2, fds=3, children=0)
            rows = [dict(elapsed=i*30, wall=1200+i*30, cycles=i*300,
                         worker=values, desktop=dict(values, pid=4)) for i in range(1, 70)]
            end = dict(status='failed', error='KeyboardInterrupt')
            path.write_text(''.join(json.dumps(x) + '\n' for x in [header, *rows, end]))
            report = inspect_soak(path, {})
            self.assertEqual(report['status'], 'interrupted')
            self.assertEqual(report['throughput']['change_percent'], 0)
            with self.assertRaisesRegex(ValueError, 'incomplete'):
                require_soak(path, {})
            rows[2]['desktop']['pid'] = 5
            del rows[5]['desktop']
            path.write_text(''.join(json.dumps(x) + '\n' for x in [header, *rows, end]))
            with self.assertRaisesRegex(ValueError, 'restarted'):
                inspect_soak(path, {})
            data = analyze(path)
            self.assertEqual(data['missing_desktop'], 1)
            self.assertEqual([r['samples'] for r in data['desktops']], [2, 1, 2, 63])
            self.assertIsNone(data['desktops'][0]['delta'])

    def test_short_segments_do_not_compare_overlapping_windows(self):
        proc = Resources(123)
        for i in range(25):
            proc.add(1000 + i*30, dict(rss=5000, fds=700 if i == 0 else 3, threads=1, children=0))
        self.assertEqual(proc.summary()['peak']['fds'], 700)
        self.assertIsNone(proc.summary()['delta'])
        proc.add(1750, dict(rss=5000, fds=3, threads=1, children=0))
        self.assertEqual(proc.summary()['delta']['fds'], 0)

    def test_performance_uses_interval_differences_and_weighted_times(self):
        rate = Throughput()
        cycles = 0
        for i in range(66):
            count = 300 if i < 36 else 240
            cycles += count
            rate.add(dict(elapsed=(i+1)*30, cycles=cycles, timing=dict(
                work_us=count*10000, sleep_us=90000*(count-int(i == 0)), sleeps=count-int(i == 0))))
        summary = rate.summary()
        self.assertAlmostEqual(summary['change_percent'], -20)
        self.assertEqual(summary['last']['work_us_per_cycle'], 10000)
        self.assertEqual(summary['first']['sleep_us_per_wait'], 90000)
        with self.assertRaisesRegex(ValueError, 'invalid workload timing'):
            rate.add(dict(elapsed=2010, cycles=cycles+300, timing=dict(sleeps=1)))
        with self.assertRaisesRegex(ValueError, 'stalled'):
            rate.add(dict(elapsed=2010, cycles=cycles))


@unittest.skipUnless(os.name == 'posix' and find_spec('psutil'), 'requires POSIX and psutil')
class Monitor(unittest.TestCase):
    def test_cpu_delta_only_after_two_heartbeats(self):
        from p0_soak import isolated_worker, watch
        program = """import time
for n in (1, 2):
    print(f'elapsed={30*n}s cycles={2*n} idle_live=true work_us=100 sleep_us=100 sleeps={1 if n==1 else 2} stages_us=[10,10,10,10,10,10,10,10]', flush=True)
    time.sleep(0.1)
print('soak passed: cycles=5 elapsed=61s')
"""
        log = io.StringIO()
        with isolated_worker([sys.executable, '-c', program], os.environ) as child:
            watch(child, 60, log, False, defer_summary=True)
        first, second = [json.loads(row)['timing'] for row in log.getvalue().splitlines()]
        self.assertNotIn('cpu_us', first)
        self.assertGreaterEqual(second['cpu_us'], 0)

    def test_interrupted_process_temp_files_are_reclaimed(self):
        from p0_soak import isolated_worker
        program = """import tempfile, time
from pathlib import Path
root = Path(tempfile.mkdtemp())
(root / 'workload.db').touch()
print(root, flush=True)
time.sleep(15)
"""
        with self.assertRaises(KeyboardInterrupt):
            with isolated_worker([sys.executable, '-c', program], os.environ) as child:
                with selectors.DefaultSelector() as selector:
                    selector.register(child.stdout, selectors.EVENT_READ)
                    self.assertTrue(selector.select(5))
                folder = Path(child.stdout.readline().decode().strip())
                self.assertTrue((folder / 'workload.db').is_file())
                raise KeyboardInterrupt
        self.assertIsNotNone(child.poll())
        self.assertFalse(folder.parent.exists())

    def test_old_and_new_heartbeats(self):
        from p0_soak import isolated_worker, watch
        for suffix in ('', ' work_us=12 sleep_us=76 sleeps=1',
                       ' work_us=12 sleep_us=76 sleeps=1 stages_us=[1,2,1,2,1,2,1,2]'):
            line = 'elapsed=30s cycles=2 idle_live=true' + suffix
            program = f"import time;print({line!r},flush=True);time.sleep(0.1);print('soak passed: cycles=3 elapsed=31s')"
            log = io.StringIO()
            with isolated_worker([sys.executable, '-c', program], os.environ) as child:
                result = watch(child, 30, log, False, defer_summary=True)
            self.assertEqual(result['cycles'], 3)
            self.assertEqual('timing' in json.loads(log.getvalue()), bool(suffix))
            if 'stages_us' in suffix:
                self.assertEqual(json.loads(log.getvalue())['timing']['stages_us'], [1, 2]*4)


if __name__ == '__main__':
    unittest.main()
