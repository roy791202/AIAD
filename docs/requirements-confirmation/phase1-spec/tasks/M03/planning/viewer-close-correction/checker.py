"""Read-only checker for the M03 viewer-close correction packet.

  python -B checker.py                   corrected models, must exit 0
  python -B checker.py --model original  RED proof against the earlier models, must exit 1

Uses explicit raises (not assert), so `python -O` cannot disable it. Needs no git, writes
nothing, and reads only the phase1-spec/tasks folder (the search takes some seconds).
"""
import argparse, copy, hashlib, json, pathlib, sys, types

P = pathlib.Path(__file__).resolve().parent
PLANNING = P.parent
MANIFEST = 'artifact-hashes.json'


class CheckFailed(Exception):
    pass


def need(ok, message):
    if not ok:
        raise CheckFailed(message)


def load(path):
    return json.loads(path.read_text(encoding='utf8'))


def lf_hash(data, ending=b'\n'):
    return hashlib.sha256(data.replace(b'\r\n', b'\n').replace(b'\n', ending)).hexdigest()


def verify_files():
    """Hashes ignore only CRLF/LF differences; every other byte counts."""
    count = 0
    for name, pinned in load(P / 'source-packet.json')['manifests_sha256_lf'].items():
        folder = PLANNING / name
        need(lf_hash((folder / MANIFEST).read_bytes()) == pinned, '%s: manifest changed' % name)
        recorded = load(folder / MANIFEST)
        need({f.name for f in folder.iterdir() if f.is_file()} - {MANIFEST, 'seal.json'} == set(recorded), '%s: file list changed' % name)
        for file, value in recorded.items():
            data = (folder / file).read_bytes()
            need(value in (lf_hash(data), lf_hash(data, b'\r\n')), '%s: %s changed' % (name, file))
            count += 1
    own = load(P / MANIFEST)
    need({f.name for f in P.iterdir() if f.is_file()} == set(own) | {MANIFEST}, 'this packet: file list differs from manifest')
    for name, value in own.items():
        actual = lf_hash((P / name).read_bytes())
        need(actual == value, 'this packet: %s changed (actual %s)' % (name, actual))
    return count, len(own)


def module(path, text=None):
    # Compiled from text so no __pycache__ is created inside the sealed folders.
    made = types.ModuleType(path.stem)
    made.__file__ = str(path)
    exec(compile(text or path.read_text(encoding='utf8'), str(path), 'exec'), made.__dict__)
    return made


CLOSE_DIR = PLANNING / 'viewer-close-integration'
REFRESH_DIR = PLANNING / 'viewer-refresh-integration'
prior = module(PLANNING / 'viewer-refresh-correction' / 'checker.py')
prior_model = module(PLANNING / 'viewer-refresh-correction' / 'document_model.py')
sealed_close = module(CLOSE_DIR / 'document_model.py')
sealed_refresh = module(REFRESH_DIR / 'document_model.py')
schema = module(CLOSE_DIR / 'schema_eval.py')
REQUEST, RESPONSE = load(CLOSE_DIR / 'request.schema.json'), load(CLOSE_DIR / 'response.schema.json')
CLOSE_VALIDATORS = (lambda x: schema.valid(REQUEST, x),
                    lambda x: schema.valid({'$defs': RESPONSE['$defs'], '$ref': '#/$defs/Error'}, x))
MODEL_TEXT = (P / 'document_model.py').read_text(encoding='utf8')


def build(text):
    """Return the rules; text None means the earlier models, which have no order, memory and click rules."""
    if text is None:
        return (lambda c: sealed_close.close(c, *CLOSE_VALIDATORS)), prior.build(), None, None, None
    m = module(P / 'document_model.py', text)
    return (lambda c: m.close(sealed_close, c, *CLOSE_VALIDATORS),
            lambda c: m.refresh(sealed_refresh, prior_model.refresh, c, *prior.VALIDATORS), m.order, m.remember, m.click)


def compare_close(run, case, want):
    snapshot = copy.deepcopy(case)
    got = run(case)
    problems = [k for k in want if got[k] != want[k]]
    problems += ['unexpected keys'] if set(got) != set(want) else []
    if not schema.valid(RESPONSE, got['response']):
        problems.append('response schema')
    if case != snapshot:
        problems.append('input mutated')
    if set(prior.containers(case)) & set(prior.containers(got)):
        problems.append('output shares objects with input')
    return problems, got


def close_state(kind, before, slots=None):
    state = copy.deepcopy(before)
    if kind == 'disabled':
        state['stale'] = True
    elif kind == 'closed':
        state.update(preview_active=False, mock={}, capabilities=[], slots=slots)
    else:
        need(kind == 'unchanged', 'unknown expected state %r' % kind)
    return state


def close_response(code, details):
    if code == 'OK':
        return {'ok': True, 'value': {'closed': True, 'content_changed': False}, 'replayed': False}
    return {'ok': False, 'error': {'code': code, 'details': details}, 'replayed': False}


def close_scenarios(run, fixtures, base):
    """Hand-written cases; steps thread the preview state and what the UI shows."""
    out = {}
    for item in fixtures['close_cases']:
        state, ui = copy.deepcopy(base['before']), item.get('ui_before')
        prior.assign(state, item.get('before', []))
        problems = []
        for number, step in enumerate(item['steps'], 1):
            case = {k: copy.deepcopy(base[k]) for k in ('request', 'provider')}
            case['before'] = state
            if ui:
                case['ui_before'] = ui
            prior.assign(case, step['set'])
            e = step['expect']
            want = {'response': close_response(e['code'], e['details']), 'state': close_state(e['state'], state, e.get('slots')),
                    'calls': fixtures['close_call_traces'][e['calls']], 'ui': e['ui'],
                    'delivered': e['code'] == 'OK', 'automatic_retry': False}
            found, got = compare_close(run, case, want)
            problems += ['step %d %s' % (number, p) for p in found]
            state, ui = got['state'], got['ui']
        out[item['id']] = problems
    return out


def close_replay(run, fixtures, sealed):
    """All sealed close fixtures, as sealed and starting from a disabled preview."""
    groups = fixtures['sealed_close_replay']
    need(sorted(i for ids in groups.values() for i in ids) == sorted(sealed), 'sealed_close_replay must list every sealed fixture exactly once')
    out = {}
    for kind, ids in groups.items():
        for name in ids:
            for start in ('as-sealed', 'stale'):
                case = copy.deepcopy(sealed[name])
                want = case.pop('expected')
                if start == 'stale':
                    case['before']['stale'] = want['state']['stale'] = True
                if kind in ('unchanged', 'disabled'):
                    want['state'] = close_state(kind, case['before'])
                    want['ui'] = 'PreviewStale' if want['state']['stale'] else 'PreviewActive'
                elif kind == 'already_closed':
                    want.update(response=close_response('OK', {}), state=copy.deepcopy(case['before']), ui='Closed', delivered=True,
                                calls=fixtures['close_call_traces']['repeat'])
                else:
                    need(kind == 'as_sealed', 'unknown group %r' % kind)
                out['%s/%s' % (name, start)] = compare_close(run, case, want)[0]
    return out


def refresh_fixtures(fixtures):
    """The earlier refresh cases with the expectations decision (a) changes, plus the new cases."""
    merged = copy.deepcopy(load(PLANNING / 'viewer-refresh-correction' / 'fixtures.json'))
    changed = fixtures['refresh_changed_expectations']
    for item in merged['cases']:
        if item['id'] in changed['viewer-refresh-correction']:
            need([s['expect']['state'] for s in item['steps']] == ['disabled'], item['id'] + ' is not a changed expectation')
            item['steps'][0]['expect']['state'] = 'unchanged'
    groups = merged['sealed_replay']
    for name in changed['viewer-refresh-integration']:
        groups['disabled'].remove(name)
        groups['unchanged'].append(name)
    merged['cases'] += copy.deepcopy(fixtures['refresh_cases'])
    return merged


def order_scenarios(order, fixtures):
    out = {}
    for item in fixtures['order_cases']:
        state = {**fixtures['order_start'], **item.get('start', {})}
        problems = []
        for number, (kind, value, want) in enumerate(item['events'], 1):
            snapshot = copy.deepcopy(state)
            code, after = order(state, (kind, value))
            if code != want:
                problems.append('event %d returned %s' % (number, code))
            if state != snapshot or after is state:
                problems.append('event %d changed its input' % number)
            if code != 'OK' and after != snapshot:
                problems.append('event %d changed state while refusing' % number)
            state = after
        if state != item['final']:
            problems.append('final state')
        out[item['id']] = problems
    return out


def memory_scenarios(remember, fixtures):
    out = {}
    for item in fixtures['memory_cases']:
        memory, problems = [], []
        for number, (*event, want) in enumerate(item['events'], 1):
            snapshot = copy.deepcopy(memory)
            code, after = remember(memory, event)
            if code != want:
                problems.append('event %d returned %s' % (number, code))
            if memory != snapshot:
                problems.append('event %d changed its input' % number)
            memory = after
        if memory != item['final']:
            problems.append('final memory')
        out[item['id']] = problems
    return out


def click_scenarios(click, fixtures):
    out = {}
    for item in fixtures['click_cases']:
        got = click(copy.deepcopy(fixtures['order_start']), item['shown'], copy.deepcopy(item['attempts']))
        out[item['id']] = [key for key, want in item['want'].items() if got[key] != want]
    return out


def evaluate(models, fixtures, close_sealed, refresh_cases, refresh_sealed, only=None):
    """`only` limits the work to one case id, so each mutant runs just the case that must catch it."""
    close, refresh, order, remember, click = models
    if only:
        fixtures, refresh_cases = {**fixtures}, {**refresh_cases, 'sealed_replay': {}}
        for key in ('close_cases', 'order_cases', 'memory_cases', 'click_cases'):
            fixtures[key] = [c for c in fixtures[key] if c['id'] == only]
        refresh_cases['cases'] = [c for c in refresh_cases['cases'] if c['id'] == only]
        name = only.split('/')[0]
        fixtures['sealed_close_replay'] = {k: [i for i in v if i == name] for k, v in fixtures['sealed_close_replay'].items()}
        close_all, close_sealed, refresh_sealed = close_sealed, {k: v for k, v in close_sealed.items() if k == name}, {'VR-001': refresh_sealed['VR-001']}
        out = {**close_scenarios(close, fixtures, close_all['CLOSE-001']), **close_replay(close, fixtures, close_sealed),
               **prior.scenarios(refresh, refresh_cases, refresh_sealed), **order_scenarios(order, fixtures), **memory_scenarios(remember, fixtures), **click_scenarios(click, fixtures)}
        need(only in out, 'unknown case id ' + only)
        return out
    out = {**close_scenarios(close, fixtures, close_sealed['CLOSE-001']), **close_replay(close, fixtures, close_sealed),
           **prior.evaluate(refresh, refresh_cases, refresh_sealed)}
    return {**out, **order_scenarios(order, fixtures), **memory_scenarios(remember, fixtures), **click_scenarios(click, fixtures)} if order else out


def verify_replay():
    """The sealed refresh review records reproduce once the two overwritten inputs are restored."""
    records = load(PLANNING / 'viewer-refresh-review' / 'fixtures.json')
    fixes = {f['index']: f for f in load(P / 'replay-correction.json')['records']}
    run = prior.build(correction_text=None)

    def same(record, case):
        result, after, calls = run(copy.deepcopy(case))
        return (result, after, calls) == (record['actual'], record['after'], record['calls'])
    broken = {i for i, r in enumerate(records) if not same(r, r['input'])}
    need(broken == set(fixes), 'records that do not replay as saved: %s' % sorted(broken))
    for i, fix in fixes.items():
        case = copy.deepcopy(records[i]['input'])
        need(records[i]['id'] == fix['id'], 'replay correction %d names another record' % i)
        prior.assign(case, fix['set'])
        need(same(records[i], case), 'corrected record still does not replay: ' + fix['id'])
    return len(records)


def verify_index():
    """Search again for every old phrase; the index must list exactly the lines found."""
    index = load(PLANNING / 'superseded-rules.json')
    root = PLANNING.parents[1]
    search = index['search']
    groups = [(r['id'], r['phrases'], r['places']) for r in index['rules'] if 'phrases' in r]
    groups += [(repr(r['phrase']), [r['phrase']], r['places']) for r in index['still_valid']]
    phrases = {p: p.encode() for _, ps, _ in groups for p in ps}
    found = {p: {} for p in phrases}
    for path in root.rglob('*'):
        name = path.relative_to(root).as_posix()
        if path.suffix not in search['suffixes'] or name.startswith(tuple(search['skip'])):
            continue
        text = path.read_bytes().lower()
        for phrase, raw in phrases.items():
            if raw in text:
                found[phrase][name] = [i for i, line in enumerate(text.split(b'\n'), 1) if raw in line]
    for label, ps, places in groups:
        actual = {}
        for phrase in ps:
            need(found[phrase], 'superseded-rules.json %s: phrase no longer found: %s' % (label, phrase))
            for name, lines in found[phrase].items():
                actual.setdefault(name, set()).update(lines)
        listed = {p['file']: p for p in places}
        need(set(listed) == set(actual), 'superseded-rules.json %s: missing %s, not found %s' % (
            label, sorted(set(actual) - set(listed)), sorted(set(listed) - set(actual))))
        for name, lines in actual.items():
            place = listed[name]
            need((place['lines'], place.get('more_lines', 0)) == (sorted(lines)[:12], max(0, len(lines) - 12)),
                 'superseded-rules.json %s: lines differ in %s: %s' % (label, name, sorted(lines)[:12]))
    for rule in index['rules']:
        for place in rule.get('fixed_places', []):
            need(place['quote'] in (root / place['file']).read_text(encoding='utf8'), 'superseded-rules.json %s: quote not found in %s' % (rule['id'], place['file']))
        need(all((root / name).exists() for name in rule['replaced_by']), 'superseded-rules.json %s: replacement missing' % rule['id'])
    need('superseded-rules.json' in (PLANNING / 'README.md').read_text(encoding='utf8'), 'planning README does not link the index')
    return sum(len(r.get('places', r.get('fixed_places', []))) for r in index['rules'])


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument('--model', choices=('corrected', 'original'), default='corrected', help='models under test (default: corrected)')
    chosen = args.parse_args().model
    sealed_count, own_count = verify_files()
    schema.audit(REQUEST)
    schema.audit(RESPONSE)
    fixtures = load(P / 'fixtures.json')
    close_sealed = {c['id']: c for c in load(CLOSE_DIR / 'fixtures.json')}
    refresh_sealed = {c['id']: c for c in load(REFRESH_DIR / 'new-fixtures.json')}
    refresh_cases = refresh_fixtures(fixtures)
    data = (fixtures, close_sealed, refresh_cases, refresh_sealed)

    baseline = evaluate(build(None), *data)
    results = baseline if chosen == 'original' else evaluate(build(MODEL_TEXT), *data)
    failed = {k: v for k, v in results.items() if v}
    for name, problems in failed.items():
        print('FAIL %s: %s' % (name, ', '.join(problems)))
    print('%s models: %d/%d passed' % (chosen, len(results) - len(failed), len(results)))
    if failed:
        return 1

    # The earlier models must fail exactly the cases this packet corrects.
    red = {c['id'] for c in fixtures['close_cases'] + fixtures['refresh_cases'] if c['original_model'] == 'RED'}
    for kind, ids in fixtures['sealed_close_replay'].items():
        if kind != 'as_sealed':
            red |= {'%s/%s' % (i, s) for i in ids for s in ('as-sealed', 'stale')}
    changed = fixtures['refresh_changed_expectations']
    red |= set(changed['viewer-refresh-correction']) | {i + '/active' for i in changed['viewer-refresh-integration']}
    actual = {k for k, v in baseline.items() if v}
    need(actual == red, 'RED set differs: %s' % sorted(actual ^ red))

    # Every mutant must be caught by comparing results, not by a hash or a crash.
    mutations = load(P / 'mutations.json')
    for m in mutations:
        run = evaluate(build(prior.mutate(MODEL_TEXT, m['old'], m['new'], m['name'])), *data, only=m['caught_by'])
        need(run[m['caught_by']], 'mutation %s: %s did not catch it' % (m['name'], m['caught_by']))
    print('RED on earlier models: %d; mutations caught: %d/%d; review records replayed: %d; superseded files listed and found: %d; files verified: %d pinned, %d own' % (
        len(red), len(mutations), len(mutations), verify_replay(), verify_index(), sealed_count, own_count))
    print('PASS (author document check only; not acceptance)')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (CheckFailed, prior.CheckFailed) as problem:
        print('FAIL ' + str(problem))
        sys.exit(1)
