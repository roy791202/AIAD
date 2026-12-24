"""Corrected preview state rules for close and refresh (Owner decisions 2026-12-24).

Document model, not product code. Responses, precedence and call order come from the sealed
models; only what the decisions change is written here. A problem with the request only returns
an error; a problem with the preview itself disables it.
"""
import copy

CALLER = ('consumer', 'window_instance')
REFRESH_RECORD = ('consumer', 'window', 'document', 'session', 'generation', 'revision', 'closed')


def error(code, details=None):
    return {'ok': False, 'error': {'code': code, 'details': details or {}}, 'replayed': False}


def close(sealed, case, valid_request, valid_error):
    before, provider = case['before'], case['provider']
    shown = case.get('ui_before') or ('Closed' if not before['preview_active'] else 'PreviewStale' if before['stale'] else 'PreviewActive')

    def answer(response, calls, disable=False):
        state = copy.deepcopy(before)
        ui = shown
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
    if out['delivered']:
        return out
    response, calls = out['response'], out['calls']
    code = response['error']['code']

    if 'provider.preview.close' in calls:
        outcome = provider['outcome']
        if type(outcome) is dict and valid_error(outcome) and response['error'] == outcome:
            # A typed refusal: not closed. The request already matched the preview, so an identity
            # refusal means the preview's own binding is gone.
            return answer(response, calls, disable=code in ('PreviewClosed', 'StaleOwner', 'MissingBinding'))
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


def refresh(sealed, prior_refresh, case, valid_request, valid_projection, valid_error):
    """Adds decisions (a), (b), (d) to ../viewer-refresh-correction/document_model.py.

    case['closing'] is absent, 'started' (close began first) or 'before_commit' (close began while
    this refresh was running).
    """
    before = case['before']
    if not sealed.identity({k: before[k] for k in REFRESH_RECORD}):
        after = copy.deepcopy(before)
        after.update(stale=True, can_act=False)
        return error('DependencyNotReady', {'dependency': 'M01_NATIVE_IDENTITY'}), after, []

    result, after, calls = prior_refresh(sealed.refresh, case, valid_request, valid_projection, valid_error)
    code = None if result['ok'] else result['error']['code']
    closing = case.get('closing')
    admitted = len(calls) > 1 or (len(calls) == 1 and code in ('StaleRevision', 'DependencyNotReady'))
    if closing == 'started' and admitted:
        return error('PreviewClosed'), copy.deepcopy(before), calls[:1]
    if closing == 'before_commit' and result['ok']:
        return error('PreviewClosed'), copy.deepcopy(before), calls[:-1]
    if len(calls) == 1 and code in ('MissingBinding', 'StaleOwner') and not case['provider']['capture']['closed']:
        after = copy.deepcopy(before)  # (a) seen at capture: the request is wrong, the preview is not
    return result, after, calls


def order(state, event):
    """Decision (d): one preview, events in the order the host commits them.

    state: handle, phase (Active, Closing, CloseUncertain, Closed), refreshing, slots.
    The handle changes only when a refresh commits.
    """
    kind, value = event
    s = copy.deepcopy(state)
    if kind in ('refresh_start', 'close_start') and value != s['handle']:
        return 'PreviewClosed', s
    if kind == 'refresh_start':
        if s['phase'] != 'Active':
            return 'PreviewClosed', s
        s['refreshing'] = True
    elif kind == 'refresh_commit':
        if not s['refreshing']:
            return 'PreviewClosed', s
        s.update(refreshing=False, handle=value)
    elif kind == 'close_start':
        if s['phase'] == 'Closed':
            return 'AlreadyClosed', s
        if s['phase'] == 'Closing':
            return 'Busy', s
        s.update(phase='Closing', refreshing=False)  # a running refresh can no longer commit
    elif kind == 'close_end':
        if value in ('closed', 'response_lost'):
            s.update(phase='Closed', slots=max(0, s['slots'] - 1))
        else:
            s['phase'] = {'refused': 'Active', 'unknown': 'CloseUncertain'}[value]
    else:
        raise ValueError(kind)
    return 'OK', s
