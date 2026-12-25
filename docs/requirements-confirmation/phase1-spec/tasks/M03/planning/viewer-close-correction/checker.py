"""Read-only checker for the M03 viewer-close correction packet.

  python -B checker.py                   corrected models, must exit 0
  python -B checker.py --model original  RED proof against the earlier models, must exit 1

Uses explicit raises (not assert), so `python -O` cannot disable it. Needs no git, writes
nothing, and reads only the phase1-spec/tasks folder (most of the time goes into opening its files).
"""
import argparse, concurrent.futures, copy, hashlib, json, pathlib, re, sys, types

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
prior_expected_state = prior.expected_state


def expected_state(kind, before, provider):
    if kind == 'recorded':  # unchanged, with the fault noted for when the close has ended
        return {**copy.deepcopy(before), 'pending_disable': True}
    return prior_expected_state(kind, before, provider)


prior.expected_state = expected_state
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
            lambda c: m.refresh(sealed_refresh, prior_model, c, *prior.VALIDATORS), m.order, m.remember, m.click)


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
            if code not in ('OK', 'Deferred') and after != snapshot:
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


def invariants(seen, kind, before, after):
    """What must hold after every event. seen: a fault was found in the current preview and it is not closed."""
    bad = []
    if seen and after['phase'] in ('Active', 'CloseUncertain') and after['can_act']:
        bad.append('a faulty preview can still be used')
    if before['phase'] == 'Closed' and after != before:
        bad.append('a closed preview changed')
    if after['phase'] == 'Closed' and (after['can_act'] or after['pending']):
        bad.append('a closed preview is usable or still has a pending fault')
    if kind == 'request' and after != before:
        bad.append('a wrong request changed the preview')
    if kind in ('fault', 'commit', 'request') and before['phase'] != 'Active' and {**after, 'pending': before['pending']} != before:
        bad.append('a refresh changed a preview that is closing')
    if after['phase'] == 'Active' and not seen and not after['can_act']:
        bad.append('a sound preview was disabled')
    if before['pending'] and not after['pending'] and after['phase'] not in ('Active', 'Closed'):
        bad.append('a pending fault was lost')
    if after['phase'] == 'Active' and after['pending']:
        bad.append('a pending fault was not applied')
    if (before['slots'] != after['slots']) != (before['phase'] != 'Closed' and after['phase'] == 'Closed'):
        bad.append('slot count')
    return bad


def explore(start, view, events, depth):
    """Every order of events up to `depth`. Equal states are continued once, which covers the same
    sequences because the models depend on nothing but the state. events(state) yields
    (label, kind, next state). Returns (sequences covered, problems)."""
    key = lambda state, seen: json.dumps([state, seen], sort_keys=True)
    layer, total, problems = {key(start, False): (start, False, 1, [])}, 0, {}
    for _ in range(depth):
        following = {}
        for state, seen, paths, trail in layer.values():
            before = view(state)
            for label, kind, new in events(state):
                after = view(new)
                now = (seen or kind in ('fault', 'refused by a fault') and before['phase'] != 'Closed') and after['phase'] != 'Closed' and kind != 'commit'
                for text in invariants(now, kind, before, after):
                    problems.setdefault(text, '%s: %s' % (text, ' > '.join(trail + [label])))
                total += paths
                old = following.get(key(new, now))
                following[key(new, now)] = (new, now, paths + (old[2] if old else 0), old[3] if old else trail + [label])
        layer = following
    return total, list(problems.values())


def explore_order(order, start):
    """The order rule alone; events that name an old handle count as wrong requests."""
    def events(state):
        handle = state['handle']
        moves = [('refresh starts', ['refresh_start', handle], 'start'), ('refresh commits', ['refresh_commit', handle + "'"], 'commit'),
                 ('refresh request error', ['refresh_error', None], 'request'), ('refresh finds a fault', ['refresh_fault', handle], 'fault'),
                 ('late fault of an old handle', ['refresh_fault', 'X'], 'request'), ('old handle refreshed', ['refresh_start', 'X'], 'request'),
                 ('old handle closed', ['close_start', 'X'], 'request'), ('close starts', ['close_start', handle], 'start')]
        if state['phase'] == 'Closing':
            moves += [('close ends: ' + v, ['close_end', v], 'refused by a fault' if v == 'refused_fault' else 'end')
                      for v in ('closed', 'response_lost', 'refused', 'refused_fault', 'unknown')]
        for label, event, kind in moves:
            code, new = order(copy.deepcopy(state), event)
            yield label, 'none' if kind == 'commit' and code != 'OK' else kind, new
    return explore(start, lambda s: {k: s[k] for k in ('handle', 'phase', 'can_act', 'pending', 'slots')}, events, 7)


class Joined:
    """The real close and refresh rules on one preview. The host part is only: copy the shared facts
    between the two records, and remember that a close is running."""
    HANDLES = ('11111111-1111-4111-8111-111111111111', '22222222-2222-4222-8222-222222222222')
    # name: (changes to a valid refresh, fault for a running refresh, fault for one refused at the start)
    REFRESHES = {
        'refresh ok': ([], False, False),
        'refresh by an untrusted caller': ([('/provider/trusted_local', False)], False, False),
        'refresh with a malformed request': ([('/request', None)], False, False),
        'refresh of an old handle': ([('/request/preview_session', '00000000-0000-4000-8000-000000000000')], False, False),
        'refresh for another generation': ([('/provider/capture/generation', '4')], False, False),
        'refresh for another document': ([('/provider/capture/document', 'document-B')], False, False),
        'refresh asks for an old revision': ([('/request/expected_revision', '7')], False, False),
        'refresh sees a damaged record': ([('/provider/capture/generation', '01')], True, True),
        'refresh sees the preview revoked': ([('/provider/capture/closed', True)], True, True),
        'refresh sees the preview is behind': ([('/provider/capture/revision', '9007199254740994')], True, True),
        'refresh finds the owner not ready': ([('/provider/ready', False)], True, True),
        'refresh fails in the codec': ([('/provider/outcome', 'Unknown')], True, False),
        'refresh finds a binding change at delivery': ([('/provider/delivery/document', 'document-B')], True, False)}
    CLOSES = {'closed': ([], 'end'), 'closed, response lost': ([('/provider/outcome', 'ResponseLostAfterCommit')], 'end'),
              'refused as Busy': ([('/provider/outcome', {'code': 'Busy', 'details': {}})], 'end'),
              'refused as StaleOwner': ([('/provider/outcome', {'code': 'StaleOwner', 'details': {}})], 'refused by a fault'),
              'outcome unknown': ([('/provider/closed_observation', {})], 'end')}

    def __init__(self, close, refresh, close_base, refresh_base):
        self.close, self.refresh, self.close_base, self.refresh_base = close, refresh, close_base, refresh_base
        r = copy.deepcopy(refresh_base['before'])
        r.update(stale=False, can_act=True, revision=refresh_base['provider']['capture']['revision'], preview_session=self.HANDLES[0])
        c = copy.deepcopy(close_base['before'])
        c['slots'] = 4
        c['identity']['preview_session'] = r['preview_session']
        self.start = {'r': r, 'c': c, 'ui': 'PreviewActive', 'closing': False}

    @staticmethod
    def view(w):
        phase = 'Closed' if not w['c']['preview_active'] else 'Closing' if w['closing'] else 'CloseUncertain' if w['ui'] == 'CloseUncertain' else 'Active'
        usable = w['r']['can_act'] and not w['r']['stale'] and not w['c']['stale'] and w['ui'] != 'CloseUncertain'
        return {'phase': phase, 'can_act': usable and phase != 'Closed', 'pending': bool(w['r'].get('pending_disable') or w['c'].get('pending_disable')),
                'handle': w['r']['preview_session'], 'slots': w['c']['slots']}

    def step(self, w, label):
        """Return (kind, next state) for one event."""
        w, name = copy.deepcopy(w), label
        if label == 'close starts':
            w['closing'] = w['c']['preview_active']
            return 'start', w
        if label.startswith('close ends: '):
            changes, kind = self.CLOSES[label[len('close ends: '):]]
            case = {k: copy.deepcopy(self.close_base[k]) for k in ('request', 'provider')}
            case.update(before=w['c'], ui_before=w['ui'])
            for part in (case['request'], case['provider']['capture'], case['provider']['delivery'], case['provider']['closed_observation']):
                part['preview_session'] = w['r']['preview_session']
            prior.assign(case, changes)
            out = self.close(case)
            w.update(c=out['state'], ui=out['ui'], closing=False)
            w['r'].pop('pending_disable', None)
            if 'pending_disable' in w['c']:
                w['r']['pending_disable'] = True
            if w['c']['stale'] or not w['c']['preview_active']:
                w['r'].update(stale=True, can_act=False, closed=not w['c']['preview_active'])
            return kind, w
        mode = None
        if w['closing'] or w['ui'] == 'CloseUncertain':
            mode = 'before_commit' if name.startswith('running ') else 'started'
        changes, running, late = self.REFRESHES[name[len('running '):] if name.startswith('running ') else name]
        case = {k: copy.deepcopy(self.refresh_base[k]) for k in ('request', 'provider')}
        case['request']['preview_session'] = w['r']['preview_session']
        case['provider']['projection']['preview_session'] = self.HANDLES[w['r']['preview_session'] == self.HANDLES[0]]
        prior.assign(case, changes)
        if name.endswith('is behind'):
            case['provider']['delivery']['revision'] = case['provider']['capture']['revision']
        case['before'] = w['r']
        if mode:
            case['closing'] = mode
        result, w['r'], _ = self.refresh(case)
        w['r'].update(retired=[])  # history only; keeps the number of different states finite
        w['c']['identity']['preview_session'] = w['r']['preview_session']
        w['c']['stale'] = w['r']['stale'] if w['c']['preview_active'] else w['c']['stale']
        if w['r'].get('pending_disable'):
            w['c']['pending_disable'] = True
        if result['ok']:
            w['ui'] = 'PreviewActive'
        elif w['c']['stale'] and w['ui'] == 'PreviewActive':
            w['ui'] = 'PreviewStale'
        fault = late if mode == 'started' else running
        return 'commit' if result['ok'] else 'fault' if fault else 'request', w

    def events(self, w):
        labels = list(self.REFRESHES) + ['close starts']
        if w['closing']:
            labels += ['running ' + n for n in self.REFRESHES] + ['close ends: ' + n for n in self.CLOSES]
        for label in labels:
            yield (label, *self.step(w, label))


def sequence_scenarios(models, fixtures, close_base, refresh_base, only=None):
    """Hand-written sequences on the joined rules, then every sequence on both."""
    close, refresh, order, *_ = models
    joined, out = Joined(close, refresh, close_base, refresh_base), {}
    for item in fixtures['joined_cases']:
        if only in (None, item['id']):
            w, problems = joined.start, []
            for number, (label, want) in enumerate(item['events'], 1):
                w = joined.step(w, label)[1]
                got = {k: joined.view(w)[k] for k in ('phase', 'can_act', 'pending')}
                if got != dict(zip(got, want)):
                    problems.append('event %d %s' % (number, got))
            out[item['id']] = problems
    if only in (None, 'ALL-ORDER'):
        COVERED['order'], out['ALL-ORDER'] = explore_order(order, fixtures['order_start'])
    if only in (None, 'ALL-JOINED'):
        COVERED['joined'], out['ALL-JOINED'] = explore(joined.start, joined.view, joined.events, 6)
    return out


COVERED = {}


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
               **prior.scenarios(refresh, refresh_cases, refresh_sealed), **order_scenarios(order, fixtures), **memory_scenarios(remember, fixtures), **click_scenarios(click, fixtures),
               **sequence_scenarios(models, fixtures, close_all['CLOSE-001'], refresh_sealed['VR-001'], only)}
        need(only in out, 'unknown case id ' + only)
        return out
    out = {**close_scenarios(close, fixtures, close_sealed['CLOSE-001']), **close_replay(close, fixtures, close_sealed),
           **prior.evaluate(refresh, refresh_cases, refresh_sealed)}
    if not order:
        return out
    return {**out, **order_scenarios(order, fixtures), **memory_scenarios(remember, fixtures), **click_scenarios(click, fixtures),
            **sequence_scenarios(models, fixtures, close_sealed['CLOSE-001'], refresh_sealed['VR-001'])}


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


def sentences(text, phrase):
    """The different passages of `text` (whitespace collapsed) that contain `phrase`, cut at sentence ends."""
    low, found, at = text.lower(), set(), -1
    source = text if len(low) == len(text) else low
    while (at := low.find(phrase, at + 1)) >= 0:
        left = re.split(r'[.;"<>{}。；]', source[max(0, at - 80):at])[-1]
        right = re.split(r'[.;"<>{}。；]', source[at + len(phrase):at + len(phrase) + 80])[0]
        found.add((left + source[at:at + len(phrase)] + right).strip())
    return found


def search_tree(search, phrases):
    """phrase -> file -> passages, for every text file below phase1-spec/tasks."""
    root = PLANNING.parents[1]
    names = [n for n in (p.relative_to(root).as_posix() for p in root.rglob('*') if p.suffix in search['suffixes'])
             if not n.startswith(tuple(search['skip']))]
    found = {p: {} for p in phrases}
    with concurrent.futures.ThreadPoolExecutor(32) as pool:  # opening the files is what takes time
        for name, data in zip(names, pool.map(lambda n: (root / n).read_bytes(), names)):
            text = ' '.join(data.decode('utf8', 'replace').split())
            low = text.lower()
            for phrase in phrases:
                if phrase in low:
                    found[phrase][name] = sentences(text, phrase)
    return found


def in_scope(search, name):
    """The folders about the M03 preview, and the files directly in M03/planning."""
    base = 'M03/planning/'
    return name.startswith(base) and ('/' not in name[len(base):] or name[len(base):].startswith(tuple(search['folders'])))


def compare_index(index, found):
    """Return (problems, notes): problems inside the preview folders, notes about everything else."""
    search, problems, notes = index['search'], [], set()
    groups = [(r['id'], r['phrases'], r['places']) for r in index['rules'] if 'phrases' in r]
    groups += [(repr(r['phrase']), [r['phrase']], r['places']) for r in index['still_valid']]
    known = {p['file'] for _, _, places in groups for p in places} | set(index['outside_known'])
    for label, phrases, places in groups:
        actual = {}
        for phrase in phrases:
            for name, passages in found[phrase].items():
                if in_scope(search, name):
                    actual.setdefault(name, set()).update(passages)
                elif name not in known:
                    notes.add(name)
        listed = {p['file']: set(p['sentences']) for p in places}
        for name in sorted(set(actual) | set(listed)):
            for text, difference in (('not in the index', actual.get(name, set()) - listed.get(name, set())),
                                     ('no longer found', listed.get(name, set()) - actual.get(name, set()))):
                problems += ['%s: %s: %s: %s' % (label, name, text, s) for s in sorted(difference)]
    return problems, sorted(notes)


def verify_index():
    """Search again for the old phrases; inside the preview folders the index must list every passage."""
    index = load(PLANNING / 'superseded-rules.json')
    root = PLANNING.parents[1]
    phrases = [p for r in index['rules'] for p in r.get('phrases', [])] + [r['phrase'] for r in index['still_valid']]
    found = search_tree(index['search'], phrases)
    problems, notes = compare_index(index, found)
    need(not problems, 'superseded-rules.json differs from the search:\n  ' + '\n  '.join(problems[:20]))
    for rule in index['rules']:
        for place in rule.get('fixed_places', []):
            text = ' '.join((root / place['file']).read_text(encoding='utf8').split())
            for quote in place['quotes']:
                need(quote in text, 'superseded-rules.json %s: quote not found in %s: %s' % (rule['id'], place['file'], quote))
        need(all((root / name).exists() for name in rule['replaced_by']), 'superseded-rules.json %s: replacement missing' % rule['id'])
    need('superseded-rules.json' in (PLANNING / 'README.md').read_text(encoding='utf8'), 'planning README does not link the index')

    # The comparison itself: unrelated edits pass, a new old-rule sentence inside the folders does not.
    phrase, name = index['rules'][0]['phrases'][0], index['rules'][0]['places'][0]['file']
    probe = lambda file: compare_index(index, {**found, phrase: {**found[phrase], file: sentences('New text: ' + phrase + ' again', phrase)}})
    need(probe('M07/planning/new.md') == ([], sorted(notes + ['M07/planning/new.md'])), 'a new file outside the preview folders must only give a note')
    need(probe('M03/planning/viewer-new/new.md')[0], 'a new old-rule sentence in a preview folder must fail')
    text = (root / name).read_text(encoding='utf8')
    shifted = ' '.join(('\n' + text.replace('\n', '\n\n')).split())
    need(all(sentences(shifted, p) == found[p].get(name, set()) for p in phrases), 'blank lines must not matter')
    for note in notes:
        print('note: %s contains an old phrase; it is outside the preview folders and not in the index' % note)
    return sum(len(r.get('places', [])) + len(r.get('fixed_places', [])) for r in index['rules'])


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
    print('sequences covered: %d of up to 7 events on the order rule, %d of up to 6 events on close and refresh together' % (COVERED['order'], COVERED['joined']))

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
    print('RED on earlier models: %d; mutations caught: %d/%d; review records replayed: %d; superseded places listed and found: %d; files verified: %d pinned, %d own' % (
        len(red), len(mutations), len(mutations), verify_replay(), verify_index(), sealed_count, own_count))
    print('PASS (author document check only; not acceptance)')
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (CheckFailed, prior.CheckFailed) as problem:
        print('FAIL ' + str(problem))
        sys.exit(1)
