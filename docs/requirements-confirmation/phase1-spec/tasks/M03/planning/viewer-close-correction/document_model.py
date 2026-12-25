"""Corrected preview state rules for close and refresh (Owner decisions 2026-12-24).

Document model, not product code. Responses, precedence and call order come from the sealed
models; only what the decisions change is written here. A problem with the request only returns
an error; a problem with the preview itself disables it. While the preview is closing, such a problem is
recorded and applied when the close has ended (settle).
"""
import copy

CALLER = ('consumer', 'window_instance')
REFRESH_RECORD = ('consumer', 'window', 'document', 'session', 'generation', 'revision', 'closed')


def error(code, details=None):
    return {'ok': False, 'error': {'code': code, 'details': details or {}}, 'replayed': False}


def close(sealed, case, valid_request, valid_error):
    """case['before'] is the state when the close ends; it may hold `pending_disable`, a fault that a
    refresh found while the preview was closing."""
    before, provider = case['before'], case['provider']
    shown = case.get('ui_before') or ('Closed' if not before['preview_active'] else 'PreviewStale' if before['stale'] else 'PreviewActive')

    def apply_pending(state, outcome):
        disable, left = settle(before.get('pending_disable', False), outcome, shown == 'CloseUncertain')
        state.pop('pending_disable', None)
        if left:
            state['pending_disable'] = True
        return disable

    def answer(response, calls, disable=False, ended=None):
        state = copy.deepcopy(before)
        ui = shown
        if ended:
            disable = apply_pending(state, ended) or disable
        if disable and before['preview_active']:
            state['stale'] = True
            ui = 'CloseUncertain' if shown == 'CloseUncertain' else 'PreviewStale'
        return {'response': response, 'state': state, 'calls': calls, 'ui': ui, 'delivered': False, 'automatic_retry': False}

    own = before['identity']
    if not sealed.identity(own):
        # (b) The preview's own record is damaged: whoever calls, whatever the request says.
        return answer(error('DependencyNotReady', {'dependency': 'M04_OWNER_INTEGRATION'}), ['native.caller.observe'], disable=True)

    out = sealed.close(case, valid_request, valid_error)
    out['state']['slots'] = max(0, out['state']['slots'])
    if not out['state']['preview_active']:
        apply_pending(out['state'], 'closed')
    if out['delivered']:
        return out
    response, calls = out['response'], out['calls']
    code = response['error']['code']

    if 'provider.preview.close' in calls:
        outcome = provider['outcome']
        if type(outcome) is dict and valid_error(outcome) and response['error'] == outcome:
            # A typed refusal: not closed. The request already matched the preview, so an identity
            # refusal means the preview's own binding is gone.
            return answer(response, calls, disable=code in ('PreviewClosed', 'StaleOwner', 'MissingBinding'), ended='refused')
        return out  # may have run, outcome not known to the UI: CloseUncertain, as sealed

    if calls == ['native.caller.observe']:
        return answer(response, calls, disable=code == 'DependencyNotReady')  # (b) damaged observation

    capture, delivery = provider['capture'], provider['delivery']
    is_owner = all(capture[k] == own[k] for k in CALLER)
    same_handle = case['request']['preview_session'] == own['preview_session'] == capture['preview_session']
    if code == 'PreviewClosed' and is_owner and same_handle:
        if before['preview_active']:
            return answer(response, calls, disable=True)  # revoked: the preview itself is gone
        # (c) Already closed: success, no provider call, no slot released.
        calls.append('native.delivery.recheck')
        if not delivery['native_live']:
            return answer(error('PreviewClosed'), calls)
        if any(delivery[k] != capture[k] for k in CALLER):
            return answer(error('UnauthorizedCaller'), calls)
        calls.append('ui.closed.deliver')
        done = answer({'ok': True, 'value': {'closed': True, 'content_changed': False}, 'replayed': False}, calls)
        done.update(ui='Closed', delivered=True)
        return done
    return answer(response, calls)  # (a) and every other failure before the provider was asked


def refresh(sealed, prior, case, valid_request, valid_projection, valid_error):
    """Adds decisions (a), (b), (d) to ../viewer-refresh-correction/document_model.py (`prior`).

    case['closing'] is absent, 'started' (close began first, or its outcome is still unknown) or
    'before_commit' (close began while this refresh was running). Once close has begun the preview
    is not changed; a problem found in the preview itself is recorded for settle().
    """
    before, closing = case['before'], case.get('closing')
    if not sealed.identity({k: before[k] for k in REFRESH_RECORD}):
        result, calls, fault = error('DependencyNotReady', {'dependency': 'M01_NATIVE_IDENTITY'}), [], True
    else:
        result, after, calls = prior.refresh(sealed.refresh, case, valid_request, valid_projection, valid_error)
        if result['ok'] and not closing:
            return result, after, calls
        code = None if result['ok'] else result['error']['code']
        # (a) Seen at capture: the request is wrong, the preview is not.
        mismatch = len(calls) == 1 and code in ('MissingBinding', 'StaleOwner') and not case['provider']['capture']['closed']
        fault = not result['ok'] and not mismatch and not prior.keeps_preview(case, code)
        if closing and (len(calls) > 1 or code in ('StaleRevision', 'DependencyNotReady') and calls):
            # The request was fine, so the refusal is that the preview is closing.
            result = error('PreviewClosed')
            if closing == 'started':  # refused before anything after the capture was looked at
                fault, calls = fault and len(calls) == 1, calls[:1]
            else:
                calls = [c for c in calls if c != 'preview.atomic.replace']
    state = copy.deepcopy(before)
    if fault and not closing:
        state.update(stale=True, can_act=False)
    elif fault and not before['closed']:
        state['pending_disable'] = True
    return result, state, calls


def settle(pending, outcome, uncertain):
    """The one rule for a fault found while closing. Returns (disable now, still pending).

    outcome: 'closed', 'refused' (certainly not closed) or 'unknown'; uncertain: an earlier close
    outcome is still unknown, so a refusal of this attempt does not prove that the preview is there.
    """
    if outcome == 'closed':
        return False, False
    if outcome == 'refused' and not uncertain:
        return pending, False
    return False, pending


def order(state, event):
    """Decision (d): one preview, events in the order the host commits them.

    state: handle, phase (Active, Closing, CloseUncertain, Closed), refreshing, slots, can_act,
    pending (a fault found while closing), uncertain (an earlier close outcome is still unknown).
    The handle changes only when a refresh commits.
    """
    kind, value = event
    s = copy.deepcopy(state)
    if kind in ('refresh_start', 'refresh_fault', 'close_start') and value != s['handle']:
        return 'PreviewClosed', s
    if kind == 'refresh_start':
        if s['phase'] != 'Active':
            return 'PreviewClosed', s
        s['refreshing'] = True
    elif kind == 'refresh_commit':
        if not s['refreshing']:
            return 'PreviewClosed', s
        s.update(refreshing=False, handle=value, can_act=True)
    elif kind == 'refresh_error':  # the request was wrong
        s['refreshing'] = False
    elif kind == 'refresh_fault':  # the preview itself is wrong, found by a running or a refused refresh
        if s['phase'] == 'Closed':
            return 'PreviewClosed', s
        s['refreshing'] = False
        if s['phase'] != 'Active':
            s['pending'] = True
            return 'Deferred', s
        s['can_act'] = False
    elif kind == 'close_start':
        if s['phase'] == 'Closed':
            return 'AlreadyClosed', s
        if s['phase'] == 'Closing':
            return 'Busy', s
        s.update(phase='Closing', refreshing=False)  # a running refresh can no longer commit
    elif kind == 'close_end':
        if s['phase'] != 'Closing':
            return 'NotClosing', s
        if value in ('closed', 'response_lost'):
            outcome = 'closed'
            s.update(phase='Closed', uncertain=False, can_act=False, slots=max(0, s['slots'] - 1))
        elif value == 'unknown':
            outcome = 'unknown'
            s.update(phase='CloseUncertain', uncertain=True, can_act=False)
        elif value in ('refused', 'refused_fault'):  # this attempt closed nothing; an earlier unknown stays unknown
            outcome = 'refused'
            s['phase'] = 'CloseUncertain' if s['uncertain'] else 'Active'
            s['pending'] = s['pending'] or value == 'refused_fault'
        else:
            raise ValueError(value)
        disable, s['pending'] = settle(s['pending'], outcome, s['uncertain'])
        if disable:
            s['can_act'] = False
    else:
        raise ValueError(kind)
    return 'OK', s


REMEMBERED = 4  # per binding, same as the preview limit


def remember(memory, event):
    """Which closed handles the host still recognises, so that closing twice can succeed.

    memory: list of [binding, window, handle], oldest first.
    """
    kind, *value = event
    m = [list(row) for row in memory]
    if kind == 'closed':
        m.append(value)
        same = [row for row in m if row[0] == value[0]]
        if len(same) > REMEMBERED:
            m.remove(same[0])
    elif kind == 'window_closed':
        m = [row for row in m if row[1] != value[0]]
    elif kind == 'close_again':
        return ('AlreadyClosed' if value in m else 'PreviewClosed'), m
    else:
        raise ValueError(kind)
    return 'OK', m


RESENDS = 1  # the only automatic resend that is allowed
ANSWERS = {'closed': 'Closed', 'refused': 'Busy', 'refused_fault': 'StaleOwner', 'response_lost': 'ResponseLost', 'unknown': 'ResultUnknown'}


def click(state, shown, attempts):
    """One press of Close in the interface, sent at once with the handle it shows.

    attempts: for each possible send, the host events that happen first and how that close ends.
    Only a refusal because a refresh replaced the handle is sent again, once, with the new handle.
    preview_now is what a failed answer has to tell the interface; its wire format is not defined here.
    """
    sent, replaced, handle = [], set(), shown
    for attempt in attempts:
        for event in attempt['first']:
            old = state['handle']
            code, state = order(state, event)
            if event[0] == 'refresh_commit' and code == 'OK':
                replaced.add(old)
        sent.append(handle)
        code, state = order(state, ['close_start', handle])
        if code == 'OK':
            state = order(state, ['close_end', attempt['answer']])[1]
            code = ANSWERS[attempt['answer']]
        if code != 'PreviewClosed' or handle not in replaced or len(sent) > RESENDS:
            break
        handle = state['handle']
    now = {'Closed': 'Closed', 'CloseUncertain': 'Unknown'}.get(state['phase'], 'NotClosed')
    return {'sent': sent, 'result': code, 'preview_now': now, 'state': state}
