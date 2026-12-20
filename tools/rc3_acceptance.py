"""Run macOS RC3 checks in a temporary directory without publishing or installing."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile

from dev_run import probe_driver
from rc_acceptance import ARCH, DEBUG, ROOT, VERSION, package, upgrade
from rc2_acceptance import faults, historical
from release_platforms import DRIVER_BASE_URL, download_record, platform_drivers, digest
from verify_release import verify


def check_artifacts(base):
    dist = base / 'dist'
    system = 'darwin'
    suffix = f'{system}-{ARCH}.json'
    build = dict(os=system, arch=ARCH, version=VERSION)
    (dist / ('build-info-' + suffix)).write_text(json.dumps(build))
    archive = next(dist.glob('*.zip'))
    records = [dict(download_record(archive, VERSION, system, ARCH, 'zip'),
                    id='superlink', kind='app')]
    # Driver kind is selected by the local executable name. Probe each kind,
    # then exercise the same filename and digest checks as the release job.
    agent = base / 'bin/drivers/sqlite-driver-agent'
    checksum = digest(agent)

    def inspect_driver(kind):
        probe = agent.with_name(f'{kind}-driver-agent')
        if probe != agent:
            os.link(agent, probe)
        meta = probe_driver(probe, kind, checksum)
        name = f'{kind}-agent_{VERSION}_{system}_{ARCH}'
        destination = dist / name
        os.link(probe, destination)
        return dict(id=kind, kind='driver', filename=name, os=system, arch=ARCH,
                    size=destination.stat().st_size, sha256=checksum,
                    url=f'{DRIVER_BASE_URL}v{VERSION}/{name}',
                    protocol=meta['protocol'], revision=meta['revision'])

    with ThreadPoolExecutor(max_workers=4) as workers:
        records.extend(workers.map(inspect_driver, platform_drivers(system, ARCH)))
    (dist / ('assets-' + suffix)).write_text(json.dumps(records))
    verify(dist, VERSION, [(system, ARCH)], require_all_drivers=True)
    print('validated package and all native agents', len(records)-1, flush=True)


def main():
    if sys.platform != 'darwin' or not ARCH or not __debug__ or os.geteuid() == 0:
        raise SystemExit('Requires non-root macOS, Python assertions, psutil and local release tags')
    sp.run([sys.executable, ROOT / 'tools/test_rc_release.py'], check=True, timeout=60)
    with tempfile.TemporaryDirectory(prefix='superlink-rc3-gate-') as temp:
        base = Path(temp).resolve()
        faults(base, DEBUG / 'update-helper')
        installed = package(base)
        check_artifacts(base)
        upgrade(base, installed, True)
        upgrade(base, installed, False)
        historical(base, installed)
    print('SuperLink macOS RC3 package checks passed')


if __name__ == '__main__':
    main()
