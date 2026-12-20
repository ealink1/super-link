"""Content inventory shared by the offline audit and both release destinations."""
import json
import re

from release_platforms import RELEASE_PLATFORMS, digest

SUMS = 'SHA256SUMS.txt'
NOTES = 'RELEASE_NOTES.md'


def regular_files(directory):
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError('missing or linked release directory')
    files = {}
    for path in directory.iterdir():
        if (path.is_symlink() or not path.is_file()
                or not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9._-]{0,160}', path.name)):
            raise ValueError('unexpected release directory entry')
        files[path.name] = path
    return files


def inventory(directory):
    return {name: (path.stat().st_size, 'sha256:' + digest(path))
            for name, path in regular_files(directory).items()}


def sums_bytes(records):
    return ''.join(f'{records[name][1].removeprefix("sha256:")}  {name}\n'
                   for name in sorted(records) if name != SUMS).encode('ascii')


def check_inventory(directory):
    records = inventory(directory)
    if SUMS not in records or not 0 < records[SUMS][0] <= 1 << 20:
        raise ValueError('missing or invalid release checksums')
    if (directory / SUMS).read_bytes() != sums_bytes(records):
        raise ValueError('release checksums differ from the complete directory')
    return records


def compare_inventory(expected, actual, label):
    if expected != actual:
        changed = sorted(n for n in expected.keys() & actual.keys() if actual[n] != expected[n])
        raise ValueError(f'{label} inventory mismatch; changed={changed} '
                         f'missing={sorted(expected.keys()-actual.keys())} '
                         f'extra={sorted(actual.keys()-expected.keys())}')


def check_build(dist, version, source):
    if not re.fullmatch('[a-f0-9]{40}', source):
        raise ValueError('expected the full source commit ID')
    notes = (dist / NOTES).read_text(encoding='utf-8')
    if not notes.startswith(f'# SuperLink v{version}\n'):
        raise ValueError('stale release notes version')
    for system, arch in RELEASE_PLATFORMS:
        suffix = f'{system}-{arch}.json'
        info = json.loads((dist / ('build-info-' + suffix)).read_bytes())
        if info.get('source') != source:
            raise ValueError(f'source commit mismatch for {system}/{arch}')
        for link in json.loads((dist / ('downloads-' + suffix)).read_bytes()):
            if f"({link['url']})" not in notes:
                raise ValueError(f'missing release notes link for {system}/{arch}')


def check_staging(directory, names, frozen):
    staged = check_inventory(directory)
    # Each destination has its own checksums. Every other asset must still
    # have the bytes reviewed before signing and admission.
    expected = {name: frozen[name] for name in names if name != SUMS}
    compare_inventory(expected, {n: r for n, r in staged.items() if n != SUMS}, 'staged release')
    return staged
