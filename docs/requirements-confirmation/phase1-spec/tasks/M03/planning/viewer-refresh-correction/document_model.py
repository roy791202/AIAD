"""Corrected refresh state rule (Owner decision 2026-12-24). Document model, not product code.

Only the failure state changes. Responses, precedence, call order and the success path come from
the sealed model, ../viewer-refresh-integration/document_model.py, passed in as `original_refresh`.
"""
import copy


def keeps_preview(case, code):
    """True when a failed refresh says nothing about the current preview, so it must not touch it."""
    if code in ('UnauthorizedCaller', 'InvalidRequest'):
        return True
    # A retired or unrelated handle. A preview that is itself closed keeps the sealed behavior.
    before = case['before']
    return code == 'PreviewClosed' and not before['closed'] and case['request']['preview_session'] != before['preview_session']


def refresh(original_refresh, case, valid_request, valid_projection, valid_error):
    result, after, calls = original_refresh(case, valid_request, valid_projection, valid_error)
    if not result['ok'] and keeps_preview(case, result['error']['code']):
        after = copy.deepcopy(case['before'])
    return result, after, calls
