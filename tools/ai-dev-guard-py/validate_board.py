"""Cross-platform Python port of validate-board.ps1 (.github/ai-dev-guard).

Faithful to Test-Board / Test-BoardRole / Test-BoardBookkeeping on `main`.
Pure functions over already-parsed JSON (dict/list). No I/O, no clock.

Known divergence from the PowerShell source: .NET DateTimeOffset.TryParse is
more lenient than this parser. We accept ISO-8601 (the only shape the board
actually stores) plus bare `YYYY-MM-DD`; exotic locale date strings that .NET
would accept are rejected here. Every date FIELD the board validates is also
gated by the ISO regex, so this affects only the root `updatedAt` leniency.
"""

from __future__ import annotations

import re
from collections.abc import Mapping
from datetime import datetime, timezone

LEVELS = ("Epic", "Feature", "Story", "Task", "Deployment")
COLS = ("Backlog", "Todo", "In Progress", "In Review", "Done")
DSTAT = ("Planned", "Deploying", "Verifying", "Released", "Rolled Back")
LIGHTS = ("Gray", "Green", "Yellow", "Red", "Blue")
TDD = ("None", "Red", "Green")
CI = ("None", "Pending", "Green", "Red")
ENVS = ("Dev", "Staging", "Prod")
RTYPES = ("Major", "Minor", "Patch", "Hotfix", "RC")
STRATS = ("Direct", "Canary", "Gradual", "FeatureFlag")
HEALTH = ("None", "Pending", "Green", "Yellow", "Red")

SEMVER = re.compile(r"^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:alpha|beta|rc)\.(?:0|[1-9]\d*)))?$")
ISO = re.compile(r"^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d(\.\d+)?)?(Z|[+-]\d\d:\d\d)$")
ID_RE = re.compile(r"^[A-Za-z0-9._-]+$")
DEV_AGENT = re.compile(r"dev[-_ ]?agent|\u958b\u767c\u4ee3\u7406|\u958b\u767c\u8005")
HEX_SHA = re.compile(r"^[0-9a-fA-F]{7,40}$")
HTTP = re.compile(r"^https?://")
TZ_END = re.compile(r"(Z|[+-]\d\d:\d\d)$")

MAX_ERRORS = 30


# ---- primitive predicates (mirror IsStr/IsNum/IsArr/IsObj/Has/Get-V) -------

def is_str(v, mx):
    return isinstance(v, str) and len(v) <= mx


def is_num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def is_arr(v):
    return isinstance(v, list)


def is_obj(v):
    return isinstance(v, Mapping)


def has(o, k):
    return is_obj(o) and k in o and o[k] is not None


def get_v(o, k):
    return o[k] if (is_obj(o) and k in o) else None


def parse_date(v):
    if not is_str(v, 40):
        return None
    s = v.strip()
    t = s[:-1] + "+00:00" if s.endswith("Z") else s
    try:
        dt = datetime.fromisoformat(t)
        return dt if dt.tzinfo else dt.replace(tzinfo=timezone.utc)
    except ValueError:
        pass
    try:
        return datetime.strptime(s, "%Y-%m-%d").replace(tzinfo=timezone.utc)
    except ValueError:
        return None


def is_iso(v):
    return is_str(v, 40) and ISO.match(v) is not None and parse_date(v) is not None


def is_dev_agent(v):
    return DEV_AGENT.search(str(v)) is not None


def _semver_parts(ver):
    m = SEMVER.match(ver)
    return (int(m.group(1)), int(m.group(2)), int(m.group(3))) if m else None


# ---- Test-Board ------------------------------------------------------------

def check_board(d):
    e: list[str] = []
    if not is_obj(d):
        return ["\u6839\u7bc0\u9ede\u5fc5\u9808\u662f\u7269\u4ef6"]
    if not (is_num(get_v(d, "version")) and d["version"] == 1):
        e.append("version \u5fc5\u9808\u662f 1")
    if not is_str(get_v(d, "project"), 200):
        e.append("project \u5fc5\u9808\u662f\u5b57\u4e32")
    if not is_str(get_v(d, "updatedAt"), 40) or parse_date(get_v(d, "updatedAt")) is None:
        e.append("updatedAt \u5fc5\u9808\u662f ISO \u6642\u9593")
    items = get_v(d, "items")
    if not is_arr(items):
        e.append("items \u5fc5\u9808\u662f\u9663\u5217")
        return e[:MAX_ERRORS]
    if len(items) > 2000:
        e.append("items \u8d85\u904e 2000 \u7b46")

    ids: set[str] = set()
    for i, it in enumerate(items):
        p = f"items[{i}]" + (f"({it['id']})" if (is_obj(it) and get_v(it, "id")) else "") + ": "
        if not is_obj(it):
            e.append(p + "\u5fc5\u9808\u662f\u7269\u4ef6")
            continue
        _id = get_v(it, "id")
        lv = get_v(it, "level")
        st = get_v(it, "status")
        lt = get_v(it, "light")
        if not is_str(_id, 40) or not ID_RE.match(_id or ""):
            e.append(p + "id \u683c\u5f0f\u932f\u8aa4")
        elif _id in ids:
            e.append(p + "id \u91cd\u8907")
        else:
            ids.add(_id)
        if lv not in LEVELS:
            e.append(p + "level \u5fc5\u9808\u662f " + "/".join(LEVELS))
        if not is_str(get_v(it, "title"), 300):
            e.append(p + "title \u5fc5\u9808\u662f\u5b57\u4e32\uff08\u2264300\uff09")
        if lv == "Deployment":
            if st not in DSTAT:
                e.append(p + "Deployment status \u5fc5\u9808\u662f " + "/".join(DSTAT))
        elif st not in COLS:
            e.append(p + "status \u5fc5\u9808\u662f " + "/".join(COLS))
        if lt not in LIGHTS:
            e.append(p + "light \u5fc5\u9808\u662f " + "/".join(LIGHTS))
        lr = get_v(it, "lightReason")
        if lt in ("Yellow", "Red") and not (is_str(lr, 200) and lr.strip()):
            e.append(p + "\u9ec3\u71c8\uff0f\u7d05\u71c8\u5fc5\u9808\u586b lightReason")

        if lv == "Deployment":
            _deployment(it, p, e)
        else:
            if st == "Done" and lt != "Blue":
                e.append(p + "Done \u5fc5\u9808\u662f\u85cd\u71c8")
            if lt == "Blue" and st != "Done":
                e.append(p + "\u85cd\u71c8\u53ea\u80fd\u5728 Done")

        if has(it, "estimate"):
            s = it["estimate"]
            if not is_obj(s):
                e.append(p + "estimate \u5fc5\u9808\u662f\u7269\u4ef6")
            else:
                if lv == "Task" and "storyPoints" in s:
                    e.append(p + "Task \u4e0d\u53ef\u6709 storyPoints\uff08\u7528 hours\uff09")
                if lv == "Story" and "hours" in s:
                    e.append(p + "Story \u4e0d\u53ef\u6709 hours\uff08\u7528 storyPoints\uff09")
                for k in ("storyPoints", "hours"):
                    if k in s and not (is_num(s[k]) and s[k] >= 0):
                        e.append(p + f"{k} \u5fc5\u9808\u662f\u975e\u8ca0\u6578\u5b57")

        for k in ("owner", "role", "sprint", "lightReason"):
            if has(it, k) and not is_str(it[k], 200):
                e.append(p + f"{k} \u5fc5\u9808\u662f\u5b57\u4e32")
        if has(it, "parentId") and not is_str(it["parentId"], 40):
            e.append(p + "parentId \u5fc5\u9808\u662f\u5b57\u4e32\u6216 null")
        if has(it, "tdd") and it["tdd"] not in TDD:
            e.append(p + "tdd \u5fc5\u9808\u662f " + "/".join(TDD))
        if has(it, "ci") and it["ci"] not in CI:
            e.append(p + "ci \u5fc5\u9808\u662f " + "/".join(CI))
        if has(it, "prUrl") and not (is_str(it["prUrl"], 500) and HTTP.match(it["prUrl"])):
            e.append(p + "prUrl \u5fc5\u9808\u662f http(s) \u7db2\u5740")

        if has(it, "bdd"):
            _bdd(it, lv, st, p, e)
        if lv == "Story" and st in ("In Review", "Done") and not has(it, "bdd") and not (
            is_arr(get_v(it, "acceptance")) and len(it["acceptance"])
        ):
            e.append(p + f"Story \u5728 {st} \u6642\u5fc5\u9808\u6709 BDD \u60c5\u5883")

        if has(it, "scenarioIds") and not (
            is_arr(it["scenarioIds"]) and len(it["scenarioIds"]) <= 50
            and all(is_str(x, 40) for x in it["scenarioIds"])
        ):
            e.append(p + "scenarioIds \u5fc5\u9808\u662f\u5b57\u4e32\u9663\u5217")
        if has(it, "remark") and not is_str(it["remark"], 2000):
            e.append(p + "remark \u5fc5\u9808\u662f\u5b57\u4e32\uff08\u6700\u591a 2000 \u5b57\uff09")
        if has(it, "notes"):
            _notes(it, p, e)
        for k in ("createdAt", "updatedAt", "startedAt", "completedAt"):
            if has(it, k) and not is_iso(it[k]):
                e.append(p + f"{k} \u5fc5\u9808\u662f\u542b\u6642\u5340\u7684 ISO 8601 \u6642\u9593")
        if is_iso(get_v(it, "startedAt")) and is_iso(get_v(it, "completedAt")) and \
                parse_date(it["completedAt"]) < parse_date(it["startedAt"]):
            e.append(p + "completedAt \u4e0d\u53ef\u65e9\u65bc startedAt")
        if is_iso(get_v(it, "createdAt")) and is_iso(get_v(it, "updatedAt")) and \
                parse_date(it["updatedAt"]) < parse_date(it["createdAt"]):
            e.append(p + "updatedAt \u4e0d\u53ef\u65e9\u65bc createdAt")
        if has(it, "history"):
            _history(it, p, e)
        if has(it, "acceptance") and not (
            is_arr(it["acceptance"]) and all(is_str(x, 500) for x in it["acceptance"])
        ):
            e.append(p + "acceptance \u5fc5\u9808\u662f\u5b57\u4e32\u9663\u5217")

    _cross_scenarioids(items, e)
    _deploy_versions(items, e)
    for it in items:
        if is_obj(it) and get_v(it, "parentId") and str(it["parentId"]) not in ids:
            who = it["id"] if get_v(it, "id") else "?"
            e.append(f"{who}: parentId {it['parentId']} \u4e0d\u5b58\u5728")
    return e[:MAX_ERRORS]


def _deployment(it, p, e):
    st = get_v(it, "status")
    lt = get_v(it, "light")
    if st == "Released" and lt != "Blue":
        e.append(p + "Released \u5fc5\u9808\u662f\u85cd\u71c8")
    if lt == "Blue" and st != "Released":
        e.append(p + "\u85cd\u71c8\u53ea\u80fd\u5728 Released")
    if st == "Rolled Back" and lt != "Red":
        e.append(p + "Rolled Back \u5fc5\u9808\u662f\u7d05\u71c8")
    ver = get_v(it, "version")
    m = SEMVER.match(ver) if is_str(ver, 40) else None
    rt = get_v(it, "releaseType")
    env_ = get_v(it, "environment")
    if not m:
        e.append(p + "version \u5fc5\u9808\u662f SemVer\uff08\u4f8b\u5982 v1.3.0 \u6216 v1.3.0-rc.1\uff09")
    if rt not in RTYPES:
        e.append(p + "releaseType \u5fc5\u9808\u662f " + "/".join(RTYPES))
    if env_ not in ENVS:
        e.append(p + "environment \u5fc5\u9808\u662f " + "/".join(ENVS))
    if has(it, "strategy") and it["strategy"] not in STRATS:
        e.append(p + "strategy \u5fc5\u9808\u662f " + "/".join(STRATS))
    if has(it, "rolloutPercent") and not (is_num(it["rolloutPercent"]) and 0 <= it["rolloutPercent"] <= 100):
        e.append(p + "rolloutPercent \u5fc5\u9808\u662f 0\uff5e100")
    if has(it, "healthChecks") and it["healthChecks"] not in HEALTH:
        e.append(p + "healthChecks \u5fc5\u9808\u662f " + "/".join(HEALTH))
    if m and ((rt == "RC") != bool(m.group(4))):
        e.append(p + "\u542b -rc/-beta \u7684\u7248\u672c releaseType \u5fc5\u9808\u662f RC\uff0c\u53cd\u4e4b\u4ea6\u7136")
    if rt == "Hotfix" and m and m.group(3) == "0":
        e.append(p + "Hotfix \u5fc5\u9808\u662f Patch \u7248\u672c\uff08PATCH > 0\uff09")
    rp = get_v(it, "rollbackPlan")
    ab = get_v(it, "approvedBy")
    if env_ == "Prod":
        if not (is_str(rp, 2000) and rp.strip()):
            e.append(p + "Prod \u5fc5\u9808\u586b rollbackPlan")
        if not (is_str(ab, 100) and ab.strip()):
            e.append(p + "Prod \u5fc5\u9808\u586b approvedBy\uff08\u9ad8\u968e\u6a21\u578b\u6216\u4f7f\u7528\u8005\uff09")
    if is_dev_agent(ab) and ab is not None:
        e.append(p + "approvedBy \u4e0d\u53ef\u4ee5\u662f\u958b\u767c\u4ee3\u7406")
    if st == "Released" and has(it, "healthChecks") and it["healthChecks"] != "Green":
        e.append(p + "Released \u6642 healthChecks \u5fc5\u9808\u662f Green")
    for k in ("gitRef", "commitSha", "rollbackRef", "approvedBy"):
        if has(it, k) and not is_str(it[k], 100):
            e.append(p + f"{k} \u5fc5\u9808\u662f\u5b57\u4e32")
    if has(it, "commitSha") and not HEX_SHA.match(str(it["commitSha"])):
        e.append(p + "commitSha \u5fc5\u9808\u662f 7\uff5e40 \u4f4d\u5341\u516d\u9032\u4f4d")
    if has(it, "rollbackPlan") and not is_str(rp, 2000):
        e.append(p + "rollbackPlan \u6700\u591a 2000 \u5b57")
    for k in ("changelogUrl", "buildUrl"):
        if has(it, k) and not (is_str(it[k], 500) and HTTP.match(it[k])):
            e.append(p + f"{k} \u5fc5\u9808\u662f http(s) \u7db2\u5740")
    for k in ("featureFlags", "includes"):
        if has(it, k) and not (is_arr(it[k]) and len(it[k]) <= 100 and all(is_str(x, 60) for x in it[k])):
            e.append(p + f"{k} \u5fc5\u9808\u662f\u5b57\u4e32\u9663\u5217\uff08\u6700\u591a 100\uff09")
    if has(it, "deployedAt") and not (
        is_str(it["deployedAt"], 40) and TZ_END.search(it["deployedAt"]) and parse_date(it["deployedAt"]) is not None
    ):
        e.append(p + "deployedAt \u5fc5\u9808\u662f\u542b\u6642\u5340\u7684 ISO 8601 \u6642\u9593")


def _bdd(it, lv, st, p, e):
    bdd = it["bdd"]
    if not is_arr(bdd) or len(bdd) > 50:
        e.append(p + "bdd \u5fc5\u9808\u662f\u9663\u5217\uff08\u6700\u591a 50\uff09")
        return
    for k, sc in enumerate(bdd):
        q = p + f"bdd[{k}] "
        if not is_obj(sc):
            e.append(q + "\u5fc5\u9808\u662f\u7269\u4ef6")
            continue
        if not is_str(get_v(sc, "id"), 40) or not ID_RE.match(get_v(sc, "id") or ""):
            e.append(q + "id \u683c\u5f0f\u932f\u8aa4")
        if not is_str(get_v(sc, "title"), 500):
            e.append(q + "title \u5fc5\u9808\u662f\u5b57\u4e32")
        if has(sc, "tests") and not (is_arr(sc["tests"]) and len(sc["tests"]) <= 50 and all(is_str(x, 200) for x in sc["tests"])):
            e.append(q + "tests \u5fc5\u9808\u662f\u5b57\u4e32\u9663\u5217")
        if get_v(sc, "status") not in TDD:
            e.append(q + "status \u5fc5\u9808\u662f " + "/".join(TDD))
    if lv == "Story" and st in ("In Review", "Done") and not (
        len(bdd) and all(is_obj(s) and s.get("status") == "Green" for s in bdd)
    ):
        e.append(p + f"Story \u5728 {st} \u6642 BDD \u60c5\u5883\u5fc5\u9808\u5168\u90e8 Green")


def _notes(it, p, e):
    ns = it["notes"]
    if not is_arr(ns) or len(ns) > 100:
        e.append(p + "notes \u5fc5\u9808\u662f\u9663\u5217\uff08\u6700\u591a 100\uff09")
        return
    for k, n in enumerate(ns):
        q = p + f"notes[{k}] "
        if not is_obj(n):
            e.append(q + "\u5fc5\u9808\u662f\u7269\u4ef6")
            continue
        if not is_str(get_v(n, "text"), 2000) or not n.get("text"):
            e.append(q + "text \u5fc5\u9808\u662f 1\uff5e2000 \u5b57")
        if has(n, "by") and not is_str(n["by"], 100):
            e.append(q + "by \u5fc5\u9808\u662f\u5b57\u4e32")
        if has(n, "at") and not (is_str(n["at"], 40) and parse_date(n["at"]) is not None):
            e.append(q + "at \u5fc5\u9808\u662f ISO \u6642\u9593")


def _history(it, p, e):
    hs = it["history"]
    if not is_arr(hs) or len(hs) > 200:
        e.append(p + "history \u5fc5\u9808\u662f\u9663\u5217\uff08\u6700\u591a 200\uff09")
        return
    for k, x in enumerate(hs):
        q = p + f"history[{k}] "
        if not is_obj(x):
            e.append(q + "\u5fc5\u9808\u662f\u7269\u4ef6")
            continue
        if not is_iso(get_v(x, "at")):
            e.append(q + "at \u5fc5\u9808\u662f\u542b\u6642\u5340\u7684 ISO 8601 \u6642\u9593")
        for f in ("from", "to", "by"):
            if has(x, f) and not is_str(x[f], 100):
                e.append(q + f"{f} \u5fc5\u9808\u662f\u5b57\u4e32")
        if has(x, "note") and not is_str(x["note"], 1000):
            e.append(q + "note \u6700\u591a 1000 \u5b57")


def _cross_scenarioids(items, e):
    scm: dict[str, object] = {}
    for it in items:
        if is_obj(it) and is_arr(get_v(it, "bdd")):
            for s in it["bdd"]:
                if is_obj(s) and get_v(s, "id"):
                    scm[str(s["id"])] = get_v(s, "status")
    for it in items:
        if not is_obj(it) or get_v(it, "level") != "Task" or not is_arr(get_v(it, "scenarioIds")):
            continue
        for s in it["scenarioIds"]:
            if str(s) not in scm:
                e.append(f"{it['id']}: scenarioIds {s} \u4e0d\u5b58\u5728")
            elif get_v(it, "tdd") == "Green" and scm[str(s)] != "Green":
                e.append(f"{it['id']}: TDD Green \u4f46\u6db5\u84cb\u7684\u60c5\u5883 {s} \u4e0d\u662f Green")


def _deploy_versions(items, e):
    ds = [it for it in items if is_obj(it) and get_v(it, "level") == "Deployment"
          and is_str(get_v(it, "version"), 40) and SEMVER.match(it["version"])]
    seen: dict[str, int] = {}
    for it in ds:
        k = re.sub(r"^v", "", it["version"]) + "@" + str(get_v(it, "environment"))
        if k in seen:
            e.append(f"{it['id']}: \u7248\u672c {it['version']} \u5728 {it['environment']} \u91cd\u8907")
        seen[k] = 1
    fm: dict[str, object] = {}
    for it in ds:
        if get_v(it, "releaseType") != "RC":
            fm[re.sub(r"^v", "", it["version"])] = it
    fin = sorted(fm.values(), key=lambda it: "%06d%06d%06d" % _semver_parts(it["version"]))
    for k in range(1, len(fin)):
        a = _semver_parts(fin[k - 1]["version"])
        b = _semver_parts(fin[k]["version"])
        t = fin[k]["releaseType"]
        if t == "Major":
            ok = b[0] > a[0] and b[1] == 0 and b[2] == 0
        elif t == "Minor":
            ok = b[0] == a[0] and b[1] > a[1] and b[2] == 0
        else:
            ok = b[0] == a[0] and b[1] == a[1] and b[2] > a[2]
        if not ok:
            e.append(f"{fin[k]['id']}: releaseType {t} \u8207\u7248\u672c {fin[k-1]['version']} \u2192 {fin[k]['version']} \u7684\u5347\u7248\u4e0d\u7b26")


# ---- Test-BoardRole --------------------------------------------------------

def check_role(old, new, role):
    e: list[str] = []
    if role not in ("dev-agent", ""):
        return []
    om: dict[str, object] = {}
    if is_obj(old) and is_arr(get_v(old, "items")):
        for it in old["items"]:
            if is_obj(it) and get_v(it, "id"):
                om[str(it["id"])] = it
    if not (is_obj(new) and is_arr(get_v(new, "items"))):
        return []
    for it in new["items"]:
        if not is_obj(it):
            continue
        o = om.get(str(get_v(it, "id")))
        _id = get_v(it, "id")

        def was(k, v):
            return o is not None and get_v(o, k) == v

        if get_v(it, "status") == "Done" and not was("status", "Done"):
            e.append(f"{_id}: \u958b\u767c\u4ee3\u7406\u4e0d\u53ef\u628a\u5361\u7247\u79fb\u5230 Done\uff08\u7531\u9a57\u8b49\uff0f\u9ad8\u968e\u6a21\u578b\u79fb\u52d5\uff09")
        if get_v(it, "light") == "Blue" and not was("light", "Blue"):
            e.append(f"{_id}: \u958b\u767c\u4ee3\u7406\u4e0d\u53ef\u8a2d\u5b9a\u85cd\u71c8")
        if get_v(it, "status") == "Released" and not was("status", "Released"):
            e.append(f"{_id}: \u958b\u767c\u4ee3\u7406\u4e0d\u53ef\u628a\u4f48\u7f72\u8a2d\u6210 Released")
        ab = get_v(it, "approvedBy")
        if ab and not (o is not None and get_v(o, "approvedBy") == ab):
            e.append(f"{_id}: \u958b\u767c\u4ee3\u7406\u4e0d\u53ef\u586b\u5beb\u6216\u4fee\u6539 approvedBy")
    return e


# ---- Test-BoardBookkeeping -------------------------------------------------

def check_bookkeeping(old, new):
    e: list[str] = []
    if not (is_obj(old) and is_arr(get_v(old, "items")) and is_obj(new) and is_arr(get_v(new, "items"))):
        return []
    om: dict[str, object] = {}
    for it in old["items"]:
        if is_obj(it) and get_v(it, "id"):
            om[str(it["id"])] = it
    for it in new["items"]:
        if not is_obj(it):
            continue
        o = om.get(str(get_v(it, "id")))
        if o is None:
            continue
        if get_v(it, "status") == get_v(o, "status") and get_v(it, "light") == get_v(o, "light"):
            continue
        if get_v(it, "updatedAt") == get_v(o, "updatedAt"):
            e.append(f"{it['id']}: \u72c0\u614b\u6216\u71c8\u865f\u8b8a\u4e86\uff0c\u4f46 updatedAt \u6c92\u66f4\u65b0")
        hn = len(it["history"]) if is_arr(get_v(it, "history")) else 0
        ho = len(o["history"]) if is_arr(get_v(o, "history")) else 0
        if hn <= ho:
            e.append(f"{it['id']}: \u72c0\u614b\u6216\u71c8\u865f\u8b8a\u4e86\uff0c\u4f46 history \u6c92\u6709\u8ffd\u52a0\u4e00\u7b46 {{at, from, to, by}}")
    return e
