<#
 看板變更範圍（PD-GUARD-BOARD-SCOPE-01；Owner 2027-01-01 定案）。只有 guard.ps1 載入，要先載入 validate-board.ps1。
   Test-BoardFieldNames  每一種 PR：欄位名稱不可重複，而且寫法和格式定義相同
   Test-BoardTaskScope   對應到 Task 的 PR：只可改自己的卡與自己涵蓋的情境
   Test-BoardReleaseScope  release/、hotfix/ 分支：只可改 Deployment 卡
 純比對，不讀 git 與環境變數；回傳錯誤字串清單，空＝通過。規則說明見 roles-and-gates.md。
#>

# --- 欄位名稱 ---
$script:FIELDS = @{
  board    = 'version', 'project', 'updatedAt', 'items', 'migration'
  item     = 'id', 'level', 'title', 'parentId', 'status', 'light', 'lightReason', 'createdAt', 'updatedAt', 'startedAt', 'completedAt', 'approvedBy', 'owner', 'role', 'sprint',
             'tdd', 'ci', 'prUrl', 'estimate', 'hours', 'scenarioIds', 'bdd', 'notes', 'history', 'remark', 'acceptance', 'legacyTask',
             'version', 'releaseType', 'environment', 'strategy', 'rolloutPercent', 'healthChecks', 'rollbackPlan', 'rollbackRef', 'gitRef', 'commitSha', 'changelogUrl', 'buildUrl', 'featureFlags', 'includes', 'deployedAt'
  estimate = 'storyPoints', 'hours'
  bdd      = 'id', 'title', 'given', 'when', 'then', 'tests', 'status'
  notes    = 'at', 'by', 'text'
  history  = 'at', 'from', 'to', 'by', 'note'
}
# $kind 是 $script:FIELDS 的鍵；空字串＝內容沒有格式定義（例如 legacyTask），只查重複
function Add-FieldNameError($el, [string]$kind, [string]$where, $e) {
  $type = $el.ValueKind.ToString()
  if ($type -ceq 'Array') { foreach ($x in $el.EnumerateArray()) { Add-FieldNameError $x $kind $where $e }; return }
  if ($type -cne 'Object') { return }
  $props = @($el.EnumerateObject())
  if ($kind -cin 'item', 'bdd') {
    foreach ($p in $props) { if ($p.Name -ceq 'id' -and $p.Value.ValueKind.ToString() -ceq 'String') { $where = if ($kind -ceq 'bdd') { "$where 的 bdd[$($p.Value.GetString())]" } else { $p.Value.GetString() } } }
  }
  $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
  foreach ($p in $props) {
    $name = $p.Name
    if (-not $seen.Add($name)) { $e.Add("${where}: 欄位名稱重複：$name") }
    elseif ($kind) {
      foreach ($known in $script:FIELDS[$kind]) {
        if ([string]::Equals($known, $name, [StringComparison]::OrdinalIgnoreCase) -and -not [string]::Equals($known, $name, [StringComparison]::Ordinal)) { $e.Add("${where}: 欄位名稱 $name 要寫成 $known") }
      }
    }
    $next = ''
    if ($kind -ceq 'board' -and $name -ceq 'items') { $next = 'item' }
    elseif ($kind -ceq 'item' -and $name -cin 'estimate', 'bdd', 'notes', 'history') { $next = $name }
    Add-FieldNameError $p.Value $next $where $e
  }
}
function Test-BoardFieldNames([string]$text) {
  $e = [Collections.Generic.List[string]]::new()
  $doc = [System.Text.Json.JsonDocument]::Parse($text)
  try { Add-FieldNameError $doc.RootElement 'board' '看板' $e } finally { $doc.Dispose() }
  return @($e | Select-Object -First 30)
}

# --- 共用比對 ---
# 內容逐字相同
function Test-Same($a, $b) {
  [string]::Equals((ConvertTo-Json -InputObject $a -Depth 64 -Compress), (ConvertTo-Json -InputObject $b -Depth 64 -Compress), [StringComparison]::Ordinal)
}
function Get-ChangedField($o, $n) {
  @(@(@($o.Keys) + @($n.Keys) | Select-Object -Unique) | Where-Object { $o.Contains($_) -ne $n.Contains($_) -or -not (Test-Same $o[$_] $n[$_]) })
}
function New-CardMap { , [Collections.Specialized.OrderedDictionary]::new([StringComparer]::Ordinal) }
function Get-CardMap($list) {
  $m = New-CardMap
  foreach ($x in $list) { if ((IsObj $x) -and $x['id']) { $m[[string]$x['id']] = $x } }
  , $m
}
# 舊紀錄原封不動，新的只接在後面
function Test-Appended($o, $n) {
  if (-not (IsArr $n)) { return $false }
  $old = @(if (IsArr $o) { $o })
  if ($n.Count -lt $old.Count) { return $false }
  for ($i = 0; $i -lt $old.Count; $i++) { if (-not (Test-Same $old[$i] $n[$i])) { return $false } }
  return $true
}
# 舊的測試都還在（順序不限）
function Test-TestsKept($o, $n) {
  if (-not (IsArr $n)) { return $false }
  $left = [Collections.Generic.List[string]]::new(); foreach ($t in $n) { $left.Add([string]$t) }
  foreach ($t in @(if (IsArr $o) { $o })) { if (-not $left.Remove([string]$t)) { return $false } }
  return $true
}
function Test-Readable($old, $new) { (IsObj $old) -and (IsArr $old['items']) -and (IsObj $new) -and (IsArr $new['items']) }
function Add-TopLevelError($old, $new, [string]$mode, $e) {
  foreach ($k in (Get-ChangedField $old $new)) { if ($k -cnotin 'items', 'updatedAt') { $e.Add("$mode 不可修改看板最上層欄位：$k") } }
}

# --- 對應到 Task 的 PR ---
# 情境：$own＝本 Task 涵蓋的情境 ID。$evidence＝有 story-evidence 標籤；$spec＝有 spec-change 標籤。
function Add-ScenarioError([string]$cid, $o, $n, $own, [bool]$spec, [bool]$evidence, $e) {
  if (-not (IsArr $n)) { $e.Add("${cid}: bdd 不可刪除"); return }
  $om = Get-CardMap $o; $nm = Get-CardMap $n
  if ($nm.Count -ne $n.Count) { $e.Add("${cid}: bdd 的情境 ID 重複或缺少") }
  foreach ($sid in $om.Keys) { if (-not $nm.Contains($sid)) { $e.Add("${cid} 的 bdd[$sid]: 不可刪除情境") } }
  foreach ($sid in $nm.Keys) {
    $b = $nm[$sid]; $at = "${cid} 的 bdd[$sid]"
    if (-not $om.Contains($sid)) {
      if (-not $spec) { $e.Add("${at}: 新增情境需要 spec-change 標籤") }
      elseif ($b['status'] -cne 'None') { $e.Add("${at}: 新情境的 status 必須是 None") }
      continue
    }
    $a = $om[$sid]; $mine = $own -ccontains $sid
    $why = if ($mine) { '' } else { '（不在對應 Task 的 scenarioIds）' }
    foreach ($k in (Get-ChangedField $a $b)) {
      if ($k -ceq 'status') {
        if ($mine -and $a['status'] -ceq 'None' -and $b['status'] -ceq 'Red') { continue }
        if ($evidence -and $b['status'] -ceq 'Green') { continue }
        $e.Add("${at}.status: 不可由 $($a['status']) 改成 $($b['status'])$why；轉 Green 需要 story-evidence 標籤")
      }
      elseif ($spec) { continue }
      elseif ($k -ceq 'tests') {
        if (-not ($mine -or $evidence)) { $e.Add("${at}.tests: 一般 Task PR 不可修改$why") }
        elseif (-not (Test-TestsKept $a['tests'] $b['tests'])) { $e.Add("${at}.tests: 只能增加，不可修改或刪除舊的") }
      }
      else { $e.Add("${at}.${k}: 修改情境內容需要 spec-change 標籤") }
    }
  }
}
function Add-NewCardError([string]$cid, $n, [bool]$mine, $om, [bool]$spec, $e) {
  if ($mine) {
    foreach ($k in 'approvedBy', 'completedAt', 'bdd') { if (Has $n $k) { $e.Add("${cid}: 新增的 Task 不可有欄位 $k") } }
    if (-not (Has $n 'parentId') -or -not $om.Contains([string]$n['parentId'])) { $e.Add("${cid}: 新增的 Task 的 parentId 必須是 base 看板已有的卡片") }
    return
  }
  if (-not $spec) { $e.Add("${cid}: 一般 Task PR 不可新增自己以外的卡片（後續工單需要 spec-change 標籤）"); return }
  if ($n['level'] -cnotin 'Task', 'Story', 'Epic') { $e.Add("${cid}: 不可新增 $($n['level']) 卡") }
  if ($n['status'] -cnotin 'Backlog', 'Todo') { $e.Add("${cid}: 新卡的 status 必須是 Backlog 或 Todo") }
  $waiting = $n['light'] -ceq 'Red' -and "$($n['lightReason'])".StartsWith('待決策：', [StringComparison]::Ordinal)
  if ($n['light'] -cne 'Gray' -and -not $waiting) { $e.Add("${cid}: 新卡的 light 必須是 Gray（待決策的卡可用 Red）") }
  foreach ($k in 'tdd', 'ci') { if ($n[$k] -cne 'None') { $e.Add("${cid}: 新卡的 $k 必須是 None") } }
  foreach ($k in 'approvedBy', 'prUrl', 'startedAt', 'completedAt') { if (Has $n $k) { $e.Add("${cid}: 新卡不可有欄位 $k") } }
  foreach ($s in @(if (IsArr $n['bdd']) { $n['bdd'] })) { if ((IsObj $s) -and $s['status'] -cne 'None') { $e.Add("${cid} 的 bdd[$($s['id'])]: 新情境的 status 必須是 None") } }
}
function Test-BoardTaskScope($old, $new, [string]$id, [bool]$spec, [bool]$evidence) {
  $e = [Collections.Generic.List[string]]::new()
  if (-not (Test-Readable $old $new)) { return @('Task PR 無法讀取 base 或 head 的 items') }
  Add-TopLevelError $old $new 'Task PR' $e
  $om = Get-CardMap $old['items']; $nm = Get-CardMap $new['items']; $task = $nm[$id]
  if (-not $task) { return @("${id}: head 看板沒有這張 Task") }
  $own = @(if (IsArr $task['scenarioIds']) { $task['scenarioIds'] }); $parent = [string]$task['parentId']
  foreach ($cid in $om.Keys) { if (-not $nm.Contains($cid)) { $e.Add("${cid}: Task PR 不可刪除卡片") } }
  foreach ($cid in $nm.Keys) {
    $n = $nm[$cid]; $mine = [string]::Equals($cid, $id, [StringComparison]::Ordinal)
    if (-not $om.Contains($cid)) { Add-NewCardError $cid $n $mine $om $spec $e; continue }
    $o = $om[$cid]
    if (Test-Same $o $n) { continue }
    $diff = Get-ChangedField $o $n
    if (-not $diff.Count) { continue }
    if ($mine -and $o['status'] -ceq 'Done') { $e.Add("${cid}: base 的狀態是 Done，不可再修改") }
    $story = $o['level'] -ceq 'Story'
    $related = $story -and ($cid -ceq $parent -or @($o['bdd'] | Where-Object { (IsObj $_) -and $own -ccontains $_['id'] }).Count)
    foreach ($k in $diff) {
      if ($k -ceq 'notes' -or ($mine -and $k -ceq 'history')) {
        if (-not ($mine -or $related -or $spec -or ($story -and $evidence))) { $e.Add("${cid}.${k}: 不是對應的 Task，一般 Task PR 不可修改") }
        elseif (-not (Test-Appended $o[$k] $n[$k])) { $e.Add("${cid}.${k}: 只能接在最後面，不可修改、刪除或插入舊紀錄之間") }
        continue
      }
      if ($mine -and $k -cin 'status', 'light', 'tdd', 'ci', 'updatedAt', 'startedAt', 'lightReason', 'prUrl') { continue }
      if ($story -and $k -ceq 'bdd') { Add-ScenarioError $cid $o['bdd'] $n['bdd'] $own $spec $evidence $e; continue }
      if ($k -ceq 'updatedAt' -and ($related -or $spec -or ($story -and $evidence))) { continue }
      if ($spec -and $o['level'] -cin 'Task', 'Story', 'Epic') {
        if ($k -cin 'title', 'estimate' -and $o['status'] -cne 'Done') { continue }
        if ($k -cin 'scenarioIds', 'parentId' -and $o['status'] -cin 'Backlog', 'Todo') { continue }
      }
      $e.Add("${cid}.${k}: " + $(if ($mine) { 'Task PR 不可修改這個欄位' } else { '不是對應的 Task，一般 Task PR 不可修改' }))
    }
  }
  return @($e | Select-Object -First 30)
}

# --- release/、hotfix/ 分支 ---
function Test-BoardReleaseScope($old, $new) {
  $e = [Collections.Generic.List[string]]::new()
  if (-not (Test-Readable $old $new)) { return @('發版 PR 無法讀取 base 或 head 的 items') }
  Add-TopLevelError $old $new '發版 PR' $e
  $om = Get-CardMap $old['items']; $nm = Get-CardMap $new['items']
  foreach ($cid in $om.Keys) { if (-not $nm.Contains($cid)) { $e.Add("${cid}: 發版 PR 不可刪除卡片") } }
  foreach ($cid in $nm.Keys) {
    $n = $nm[$cid]; $o = $om[$cid]
    if ($o -and (Test-Same $o $n)) { continue }
    $diff = if ($o) { Get-ChangedField $o $n } else { @() }
    if ($o -and -not $diff.Count) { continue }
    if ($n['level'] -cne 'Deployment' -or ($o -and $o['level'] -cne 'Deployment')) { $e.Add("${cid}: 發版 PR 只可新增或修改 Deployment 卡" + $(if ($diff.Count) { '（改了：' + ($diff -join ', ') + '）' })); continue }
    foreach ($k in $diff) { if ($k -cin 'notes', 'history' -and -not (Test-Appended $o[$k] $n[$k])) { $e.Add("${cid}.${k}: 只能接在最後面，不可修改、刪除或插入舊紀錄之間") } }
  }
  return @($e | Select-Object -First 30)
}
