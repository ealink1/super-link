"""Exercise the native app on disposable, synthetic SQLite workspaces."""
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess as sp
import sys
import tempfile
import time

import psutil
from rc_acceptance import DEBUG, ROOT, VERSION


def launch(root, iteration):
    health = root / 'updates' / f'health-{iteration}.json'
    env = dict(os.environ, SUPERLINK_DATA_ROOT=str(root),
               SUPERLINK_DRIVERS_DIR=str(ROOT / 'bin/drivers'))
    started = time.monotonic()
    child = sp.Popen([DEBUG / 'superlink', '--data-root', root, '--health-file', health,
                      '--health-token', 'stress'], env=env, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    try:
        proc = psutil.Process(child.pid)
        peak = 0
        ready = None
        while child.poll() is None and time.monotonic() - started < 45:
            peak = max(peak, proc.memory_info().rss)
            if health.exists() and ready is None:
                assert json.loads(health.read_text()) == dict(pid=child.pid, token='stress', version=VERSION)
                ready = time.monotonic()
            if ready and time.monotonic() - ready >= 1:
                print(dict(run=iteration, ready_ms=round(1000*(ready-started)),
                           peak_mib=round(peak/1048576, 1), threads=proc.num_threads(),
                           fds=proc.num_fds(), children=len(proc.children())), flush=True)
                return
            time.sleep(0.025)
        raise RuntimeError('native process failed to stay healthy')
    finally:
        if child.poll() is None:
            child.kill()
        child.wait(timeout=10)


def seed(path):
    with closing(sqlite3.connect(path)) as db:
        db.execute('PRAGMA foreign_keys=ON')
        db.executemany('INSERT INTO profiles VALUES(?,?,?,?,1)', (
            (str(i), f'fixture-{i}', json.dumps(dict(id=str(i), name=f'fixture-{i}')), '')
            for i in range(1000)))
        sql = 'SELECT 1 /*' + 'x' * 8192 + '*/'
        def drafts():
            for i in range(12000):
                profile = str(i % 1000) if i >= 300 else '0'
                draft = dict(id=f'tab-{i}', profileId=profile, closed=i >= 3000, text=sql)
                yield draft['id'], profile, json.dumps(draft)
        db.executemany('INSERT INTO drafts VALUES(?,?,?)', drafts())
        db.execute("""WITH RECURSIVE numbers(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM numbers WHERE n<500000)
                   INSERT INTO history SELECT n, CAST(n%1000 AS TEXT), 'SELECT ?',1,1,1,n FROM numbers""")
        db.executemany('INSERT INTO settings VALUES(?,?)', ((f'rc.{i}', 'true') for i in range(6000)))
        db.execute("INSERT OR REPLACE INTO settings VALUES('sql.tabOrder.0', ?)",
                   (json.dumps([f'tab-{i}' for i in range(300)]),))
        db.commit()


def check(path):
    with closing(sqlite3.connect(path.as_uri()+'?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        assert not db.execute('PRAGMA foreign_key_check').fetchall()
        for table, count in [('profiles', 1000), ('history', 500000), ('drafts', 12000)]:
            assert db.execute(f'SELECT count(*) FROM {table}').fetchone() == (count,)
        query = 'SELECT id FROM history WHERE profile_id=? ORDER BY id DESC LIMIT 50'
        start = time.monotonic()
        for i in range(250):
            assert len(db.execute(query, (str(i),)).fetchall()) == 50
        print('250 history lookups ms', round((time.monotonic()-start)*1000), flush=True)


if __name__ == '__main__':
    if sys.platform != 'darwin' or not __debug__:
        raise SystemExit('Requires macOS and Python assertions')
    with tempfile.TemporaryDirectory(prefix='superlink-rc3-') as temp:
        root = Path(temp).resolve()
        (root / 'updates').mkdir()
        launch(root, 0)
        state = root / 'state.db'
        seed(state)
        for run in range(1, 4):
            launch(root, run)
            check(state)
