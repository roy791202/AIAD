"""Read-only checker for the M03 viewer-refresh correction packet.

  python -B checker.py                   corrected model, must exit 0
  python -B checker.py --model original  RED proof against the sealed model, must exit 1

Uses explicit raises (not assert), so `python -O` cannot disable it. Needs no git, writes
nothing, and reads only this folder and ../viewer-refresh-integration.
"""
import argparse, copy, hashlib, json, pathlib, sys, types

P = pathlib.Path(__file__).resolve().parent
SEALED = P.parent / 'viewer-refresh-integration'
MANIFEST = 'artifact-hashes.json'


class CheckFailed(Exception):
    pass


def need(ok, message):
    if not ok:
        raise CheckFailed(message)


def load(path):
    return json.loads(path.read_text(encoding='utf8'))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def lf(data):
    return data.replace(b'\r\n', b'\n')


def verify_files():
    """Hashes ignore only CRLF/LF differences; every other byte counts."""
    source = load(P / 'source-packet.json')
    names = {f.name for f in SEALED.iterdir() if f.is_file()}
    seal = (SEALED / 'seal.json').read_bytes()
    need(digest(lf(seal)) == source['seal_sha256_lf'], 'sealed packet: seal.json changed')

    def matches(path, recorded):
        text = lf(path.read_bytes())
        return recorded in (digest(text), digest(text.replace(b'\n', b'\r\n')))
    need(matches(SEALED / MANIFEST, json.loads(seal)['artifact_manifest_sha256']), 'sealed packet: manifest changed')
    recorded = load(SEALED / MANIFEST)
    need(names == set(recorded) | {MANIFEST, 'seal.json'}, 'sealed packet: file list changed')
    for name, value in recorded.items():
        need(matches(SEALED / name, value), 'sealed packet: %s changed' % name)

    own = load(P / MANIFEST)
    need({f.name for f in P.iterdir() if f.is_file()} == set(own) | {MANIFEST}, 'this packet: file list differs from manifest')
    for name, value in own.items():
        actual = digest(lf((P / name).read_bytes()))
        need(actual == value, 'this packet: %s changed (actual %s)' % (name, actual))
    return len(recorded) + 2, len(own)


def module(name, text):
    # Compiled from text so no __pycache__ is created inside the sealed folder.
    made = types.ModuleType(name)
    exec(compile(text, name, 'exec'), made.__dict__)
    return made


ORIGINAL_TEXT = (SEALED / 'document_model.py').read_text(encoding='utf8')
CORRECTION_TEXT = (P / 'document_model.py').read_text(encoding='utf8')
schema = module('schema_eval', (SEALED / 'schema_eval.py').read_text(encoding='utf8'))
REQUEST = load(SEALED / 'request.schema.json')
RESPONSE = load(SEALED / 'response.schema.json')
VALIDATORS = (
    lambda x: schema.valid(REQUEST, x),
    lambda x: schema.valid({'$defs': RESPONSE['$defs'], '$ref': '#/$defs/Preview'}, x),
    lambda x: schema.valid({'$defs': RESPONSE['$defs'], '$ref': '#/$defs/Error'}, x),
)


def build(original_text=ORIGINAL_TEXT, correction_text=CORRECTION_TEXT):
    original = module('original_model', original_text).refresh
    if correction_text is None:
        return lambda case: original(case, *VALIDATORS)
    corrected = module('corrected_model', correction_text).refresh
    return lambda case: corrected(original, case, *VALIDATORS)


def assign(case, changes):
    for pointer, value in changes:
        keys = pointer.strip('/').split('/')
        target = case
        for key in keys[:-1]:
            target = target[key]
        target[keys[-1]] = copy.deepcopy(value)


def expected_state(kind, before, provider):
    after = copy.deepcopy(before)
    if kind == 'disabled':
        after.update(stale=True, can_act=False)
    elif kind == 'replaced':
        new = copy.deepcopy(provider['projection'])
        after.update(retired=before['retired'] + [before['preview_session']], preview_session=new['preview_session'],
                     projection=new, revision=provider['capture']['revision'], sequence='1', stale=False, can_act=True)
    else:
        need(kind == 'unchanged', 'unknown expected state %r' % kind)
    return after


def containers(value):
    if isinstance(value, (dict, list)):
        yield id(value)
        for child in (value.values() if isinstance(value, dict) else value):
            yield from containers(child)


def compare(run, case, result, state, calls):
    """Return the names of everything that differs, details included."""
    snapshot = copy.deepcopy(case)
    got, after, trace = run(case)
    problems = []
    if got != result:
        problems.append('response')
    if after != state:
        problems.append('state')
    if trace != calls:
        problems.append('calls')
    if not schema.valid(RESPONSE, got):
        problems.append('response schema')
    if case != snapshot:
        problems.append('input mutated')
    if set(containers(case)) & set(containers([got, after])):
        problems.append('output shares objects with input')
    return problems, after


def scenarios(run, fixtures, sealed):
    """Hand-written cases; a case with several steps threads the preview state through them."""
    out = {}
    for item in fixtures['cases']:
        state = {**copy.deepcopy(sealed['VR-001']['before']), **fixtures['active_preview'], **item.get('before', {})}
        problems = []
        for number, step in enumerate(item['steps'], 1):
            case = {k: copy.deepcopy(sealed['VR-001'][k]) for k in ('request', 'provider')}
            case['before'] = state
            assign(case, step.get('set', []))
            want = step['expect']
            if want['code'] == 'OK':
                result = {'ok': True, 'value': case['provider']['projection'], 'replayed': False}
            else:
                result = {'ok': False, 'error': {'code': want['code'], 'details': want['details']}, 'replayed': False}
            found, after = compare(run, case, result, expected_state(want['state'], state, case['provider']),
                                   fixtures['call_traces'][want['calls']])
            problems += ['step %d %s' % (number, p) for p in found]
            state = after
        out[item['id']] = problems
    return out


def replay(run, fixtures, sealed):
    """All sealed fixtures, first as sealed, then starting from an active preview."""
    groups = fixtures['sealed_replay']
    listed = [i for ids in groups.values() for i in ids]
    need(sorted(listed) == sorted(sealed), 'sealed_replay must list every sealed fixture exactly once')
    out = {}
    for kind, ids in groups.items():
        for name in ids:
            item = sealed[name]
            out[name + '/as-sealed'] = compare(run, item, item['expected'], item['expected_after'], item['expected_calls'])[0]
            active = copy.deepcopy(item)
            active['before'].update(fixtures['active_preview'])
            state = expected_state(kind, active['before'], active['provider'])
            out[name + '/active'] = compare(run, active, item['expected'], state, item['expected_calls'])[0]
    return out


def evaluate(run, fixtures, sealed):
    return {**scenarios(run, fixtures, sealed), **replay(run, fixtures, sealed)}


def mutate(text, old, new, name):
    need(text.count(old) == 1, 'mutation %s: anchor found %d times' % (name, text.count(old)))
    return text.replace(old, new)


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument('--model', choices=('corrected', 'original'), default='corrected', help='model under test (default: corrected)')
    chosen = args.parse_args().model
    sealed_count, own_count = verify_files()
    schema.audit(REQUEST)
    schema.audit(RESPONSE)
    fixtures = load(P / 'fixtures.json')
    sealed = {c['id']: c for c in load(SEALED / 'new-fixtures.json')}
    ids = [c['id'] for c in fixtures['cases']]
    need(len(set(ids)) == len(ids), 'duplicate case id')

    baseline = evaluate(build(correction_text=None), fixtures, sealed)
    results = baseline if chosen == 'original' else evaluate(build(), fixtures, sealed)
    failed = {k: v for k, v in results.items() if v}
    for name, problems in failed.items():
        print('FAIL %s: %s' % (name, ', '.join(problems)))
    print('%s model: %d/%d passed (%d hand-written cases, %d sealed fixtures x2)' % (
        chosen, len(results) - len(failed), len(results), len(ids), len(sealed)))
    if failed:
        return 1

    # The sealed model must fail exactly the cases this packet corrects, and only on state.
    red = {c['id'] for c in fixtures['cases'] if c['original_model'] == 'RED'}
    red |= {i + '/active' for i in fixtures['sealed_replay']['unchanged']}
    actual = {k for k, v in baseline.items() if v}
    need(actual == red, 'RED set differs: %s' % sorted(actual ^ red))
    need(all(p.endswith('state') for v in baseline.values() for p in v), 'sealed model differs on more than state')

    # Every mutant must be caught by comparing results, not by a hash or a crash.
    mutations = load(P / 'mutations.json')
    for m in mutations:
        text = {'original': ORIGINAL_TEXT, 'correction': CORRECTION_TEXT}
        text[m['target']] = mutate(text[m['target']], m['old'], m['new'], m['name'])
        caught = [k for k, v in evaluate(build(text['original'], text['correction']), fixtures, sealed).items() if v]
        need(caught, 'mutation survived: ' + m['name'])
        need(not m.get('caught_by') or m['caught_by'] in caught, 'mutation %s: %s did not catch it' % (m['name'], m.get('caught_by')))
    print('RED on sealed model: %d; mutations caught: %d/%d; files verified: %d sealed, %d own' % (
        len(red), len(mutations), len(mutations), sealed_count, own_count))
    print('PASS (author document check only; not acceptance)')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except CheckFailed as error:
        print('FAIL ' + str(error))
        sys.exit(1)
