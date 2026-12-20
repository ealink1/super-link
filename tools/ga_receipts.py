"""Keep non-secret signing evidence separate from public release files."""
import json
import os
from pathlib import Path
import re
import uuid

from release_platforms import agent_package, digest

PARTS = ('app', 'installer', 'agent')


def submission_id(value):
    if not isinstance(value, str):
        raise ValueError('missing notary request ID')
    parsed = uuid.UUID(value)
    if not parsed.int or str(parsed) != value.lower():
        raise ValueError('invalid notary request ID')
    return str(parsed)


def record_notary(path, response, standalone):
    directory = os.getenv('SUPERLINK_NOTARY_RECEIPTS')
    if not directory:
        return
    if response.get('status') != 'Accepted':
        raise ValueError('cannot record an unaccepted submission')
    folder = Path(directory)
    folder.mkdir(parents=True, exist_ok=True)
    part = 'agent' if standalone else 'app' if path.is_dir() else 'installer'
    signed = path / 'Contents/MacOS/superlink' if part == 'app' else path
    receipt = dict(request=submission_id(response.get('id')))
    if standalone and path.is_dir():
        receipt['binaries'] = {item.name: digest(item) for item in path.iterdir()}
    else:
        receipt['sha256'] = digest(signed)
    with (folder / f'{part}.json').open('x', encoding='utf-8') as output:
        json.dump(receipt, output)


def apple_submissions(app, installer, agents, query):
    directory = os.getenv('SUPERLINK_NOTARY_RECEIPTS')
    if not directory or not agents:
        raise ValueError('missing notary records or standalone agents')
    ids = {}
    targets = dict(app=[app / 'Contents/MacOS/superlink'], installer=[installer], agent=agents)
    for part, paths in targets.items():
        record = json.loads((Path(directory) / f'{part}.json').read_bytes())
        if part == 'agent' and 'binaries' in record:
            expected = record['binaries']
            packages = [agent_package(path.name.split('-agent_', 1)[0]) for path in paths]
            if (not isinstance(expected, dict) or set(packages) != set(expected)
                    or any(digest(path) != expected[key] for path, key in zip(paths, packages))):
                raise ValueError('notarized driver group changed after acceptance')
        elif any(digest(path) != record['sha256'] for path in paths):
            raise ValueError(f'notarized {part} changed after acceptance')
        request = submission_id(record['request'])
        result = query('xcrun', 'notarytool', 'info', request, '--keychain-profile',
                       os.environ['SUPERLINK_MAC_NOTARY_PROFILE'], '--output-format', 'json')
        response = json.loads(result.stdout)
        if response.get('status') != 'Accepted' or submission_id(response.get('id')) != request:
            raise ValueError(f'notary service cannot confirm {part}')
        ids[part] = request
    return ids


def validate_signing(value, system):
    if not isinstance(value, dict) or not re.fullmatch('[0-9A-F]{40}', str(value.get('publisher', ''))):
        raise ValueError('missing native publisher evidence')
    if system == 'darwin':
        ids = value.get('notary')
        if (not isinstance(ids, dict) or set(ids) != set(PARTS)
                or len({submission_id(v) for v in ids.values()}) != len(PARTS)):
            raise ValueError('missing or duplicate notary receipt')
    elif system != 'windows' or value.get('timestamped') is not True:
        raise ValueError('missing Windows timestamp verification')
