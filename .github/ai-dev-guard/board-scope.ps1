<#
 看板的讀取與變更範圍（PD-GUARD-BOARD-SCOPE-01；Owner 2027-01-01 定案）。只有 guard.ps1 載入，要先載入 validate-board.ps1。
   Read-BoardFile          每一種 PR：檔案是 UTF-8（沒有 BOM）、最外層是物件、欄位名稱與固定選項的寫法和格式定義相同
   Find-PrTask             標題與分支對應到哪一張 Task
   Test-BoardTaskScope     對應到 Task 的 PR：只可改自己的卡與自己涵蓋的情境
   Test-BoardReleaseScope  release/、hotfix/ 分支：只可改 Deployment 卡
 不讀 git 與環境變數；錯誤以字串清單回傳，空＝通過。規則說明見 roles-and-gates.md。
 名稱與值一律逐字比對（Test-Equal、Test-In、Ordinal 的集合），不用 -ceq、-cin。
#>

function Test-Equal($a, $b) { [string]::Equals([string]$a, [string]$b, [StringComparison]::Ordinal) }
function Test-In($value, $list) { [Array]::IndexOf([string[]]@($list), [string]$value) -ge 0 }
function New-NameSet($list) {
  $set = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
  foreach ($x in $list) { [void]$set.Add([string]$x) }
  , $set
}

# --- 讀取與格式 ---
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
# 固定選項的欄位；清單來自 validate-board.ps1
$script:CHOICES = @{
  item = @{ level = $script:LEVELS; status = $script:COLS + $script:DSTAT; light = $script:LIGHTS; tdd = $script:TDD; ci = $script:CI
            releaseType = $script:RTYPES; environment = $script:ENVS; strategy = $script:STRATS; healthChecks = $script:HEALTH }
  bdd  = @{ status = $script:TDD }
}
foreach ($kind in @($script:FIELDS.Keys)) { $script:FIELDS[$kind] = New-NameSet $script:FIELDS[$kind] }
foreach ($kind in $script:CHOICES.Keys) { foreach ($k in @($script:CHOICES[$kind].Keys)) { $script:CHOICES[$kind][$k] = New-NameSet $script:CHOICES[$kind][$k] } }
$script:NEST = New-NameSet 'estimate', 'bdd', 'notes', 'history'
$script:OBJECT = [System.Text.Json.JsonValueKind]::Object; $script:ARRAY = [System.Text.Json.JsonValueKind]::Array; $script:STRING = [System.Text.Json.JsonValueKind]::String
# $kind 是 $script:FIELDS 的鍵；空字串＝內容沒有格式定義（例如 legacyTask），只查重複
function Add-FormatError($el, [string]$kind, [string]$where, $e) {
  if ($el.ValueKind -eq $script:ARRAY) { foreach ($x in $el.EnumerateArray()) { if ($x.ValueKind -ne $script:STRING) { Add-FormatError $x $kind $where $e } }; return }
  if ($el.ValueKind -ne $script:OBJECT) { return }
  $props = @($el.EnumerateObject()); $names = $null; $choices = $null
  if ($kind) {
    $names = $script:FIELDS[$kind]; $choices = $script:CHOICES[$kind]
    if ($choices) {
      foreach ($p in $props) {
        if (-not (Test-Equal $p.Name 'id') -or $p.Value.ValueKind -ne $script:STRING) { continue }
        $id = $p.Value.GetString()
        $where = if (Test-Equal $kind 'bdd') { "$where 的 bdd[$id]" } else { $id }
        if ($id -cnotmatch '\A[A-Za-z0-9._-]+\z') { $e.Add("${where}: id 格式錯誤") }
        break
      }
    }
  }
  $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
  foreach ($p in $props) {
    $name = $p.Name; $value = $p.Value
    if (-not $seen.Add($name)) { $e.Add("${where}: 欄位名稱重複：$name") }
    elseif ($names -and -not $names.Contains($name)) {
      $known = @($names | Where-Object { [string]::Equals($_, $name, [StringComparison]::OrdinalIgnoreCase) })
      if ($known.Count) { $e.Add("${where}: 欄位名稱 $name 要寫成 $($known[0])") }
      elseif ($name -cnotmatch '\A[A-Za-z][A-Za-z0-9_]*\z') { $e.Add("${where}: 欄位名稱只能用英文字母、數字與底線：$name") }
    }
    if ($value.ValueKind -eq $script:STRING) {
      if ($choices -and $choices[$name] -and -not $choices[$name].Contains($value.GetString())) { $e.Add("${where}.${name}: 必須完全等於 " + ($choices[$name] -join '/') + ' 其中之一') }
    }
    elseif ($value.ValueKind -eq $script:ARRAY -or $value.ValueKind -eq $script:OBJECT) {
      $next = if ((Test-Equal $kind 'board') -and (Test-Equal $name 'items')) { 'item' } elseif ((Test-Equal $kind 'item') -and $script:NEST.Contains($name)) { $name } else { '' }
      Add-FormatError $value $next $where $e
    }
  }
}
# 回傳 @{ board; unreadable; errors }；讀不了時 board 是 $null，unreadable 是原因
function Read-BoardFile([string]$path) {
  $e = [Collections.Generic.List[string]]::new(); $board = $null; $unreadable = $null
  try {
    $bytes = [IO.File]::ReadAllBytes($path)
    if (($bytes.Count -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) -or
        ($bytes.Count -ge 2 -and (($bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE) -or ($bytes[0] -eq 0xFE -and $bytes[1] -eq 0xFF)))) { throw '必須是 UTF-8，而且沒有 BOM' }
    try { $text = [Text.UTF8Encoding]::new($false, $true).GetString($bytes) } catch { throw '必須是 UTF-8，而且沒有 BOM' }
    $doc = [System.Text.Json.JsonDocument]::Parse($text)
    try {
      if ($doc.RootElement.ValueKind -ne [System.Text.Json.JsonValueKind]::Object) { throw '最外層必須是物件' }
      Add-FormatError $doc.RootElement 'board' '看板' $e
    } finally { $doc.Dispose() }
    $board = Read-BoardJson $text
    if (-not (IsObj $board)) { $board = $null; throw '最外層必須是物件' }
  } catch { $unreadable = $_.Exception.Message }
  return @{ board = $board; unreadable = $unreadable; errors = @($e | Select-Object -First 30) }
}

# --- 對應的 Task ---
# 一個 PR 只對應一張 Task。標題優先；標題沒有時，看 feature/<Task ID>-<slug>（符合多張時取最長的 ID）。
# 分支（不論前綴、有沒有 slug）寫了已有的 Task 時，必須和標題是同一張。回傳 @{ card; errors }
function Find-PrTask($tasks, [string]$title, [string]$ref) {
  $e = [Collections.Generic.List[string]]::new(); $card = $null
  $options = [Text.RegularExpressions.RegexOptions]'IgnoreCase, CultureInvariant'
  $byTitle = @(); $named = @(); $byRef = $null
  foreach ($t in $tasks) {
    $id = [string]$t['id']; $word = [regex]::Escape($id)
    if (-not $id) { continue }
    if ([regex]::IsMatch($title, '(^|[\s\[(,/:])' + $word + '([\s\]),/:]|$)')) { $byTitle += $t }
    foreach ($m in [regex]::Matches($ref, '(?<![A-Za-z0-9])' + $word + '(?![A-Za-z0-9])', $options)) { $named += @{ id = $id; from = $m.Index; to = $m.Index + $m.Length } }
    if ([regex]::IsMatch($ref, '\Afeature/' + $word + '-', $options) -and (-not $byRef -or $id.Length -gt ([string]$byRef['id']).Length)) { $byRef = $t }
  }
  if ($byTitle.Count) { $card = $byTitle[0] } else { $card = $byRef }
  if ($byTitle.Count -gt 1) { $e.Add('PR 標題對應到多張 Task，只能有一張：' + (@($byTitle | ForEach-Object { $_['id'] }) -join ', ')) }
  elseif ($byTitle.Count) {
    # 一張的 ID 是另一張的一部分時，只算較長的那張；只差大小寫的 ID 位置相同，有標題那張就可以
    $own = @($named | Where-Object { Test-Equal $_.id $card['id'] })
    foreach ($x in $named) {
      $inside = @($named | Where-Object { $_.from -le $x.from -and $_.to -ge $x.to -and ($_.to - $_.from) -gt ($x.to - $x.from) }).Count
      $same = @($own | Where-Object { $_.from -eq $x.from -and $_.to -eq $x.to }).Count
      if (-not $inside -and -not $same) { $e.Add("PR 標題對應 $($card['id'])，分支對應 $($x.id)，必須是同一張 Task"); break }
    }
  }
  return @{ card = $card; errors = @($e) }
}

# --- 共用比對 ---
# 內容相同：欄位的先後不算，其餘逐字相同
function ConvertTo-Ordered($v) {
  if (IsObj $v) {
    $m = [Collections.Generic.SortedDictionary[string, object]]::new([StringComparer]::Ordinal)
    foreach ($k in $v.Keys) { $m[[string]$k] = ConvertTo-Ordered $v[$k] }
    return $m
  }
  if (IsArr $v) { return , @(foreach ($x in $v) { , (ConvertTo-Ordered $x) }) }
  return $v
}
function Test-Same($a, $b) {
  if (Test-Equal (ConvertTo-Json -InputObject $a -Depth 64 -Compress) (ConvertTo-Json -InputObject $b -Depth 64 -Compress)) { return $true }
  Test-Equal (ConvertTo-Json -InputObject (ConvertTo-Ordered $a) -Depth 64 -Compress) (ConvertTo-Json -InputObject (ConvertTo-Ordered $b) -Depth 64 -Compress)
}
function Get-ChangedField($o, $n) {
  @((New-NameSet (@($o.Keys) + @($n.Keys))) | Where-Object { $o.Contains($_) -ne $n.Contains($_) -or -not (Test-Same $o[$_] $n[$_]) })
}
function Get-CardMap($list) {
  $m = [Collections.Specialized.OrderedDictionary]::new([StringComparer]::Ordinal)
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
  foreach ($k in (Get-ChangedField $old $new)) { if (-not (Test-In $k 'items', 'updatedAt')) { $e.Add("$mode 不可修改看板最上層欄位：$k") } }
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
      elseif (-not (Test-Equal $b['status'] 'None')) { $e.Add("${at}: 新情境的 status 必須是 None") }
      continue
    }
    $a = $om[$sid]; $mine = $own.Contains($sid)
    $why = if ($mine) { '' } else { '（不在對應 Task 的 scenarioIds）' }
    foreach ($k in (Get-ChangedField $a $b)) {
      if (Test-Equal $k 'status') {
        if ($mine -and (Test-Equal $a['status'] 'None') -and (Test-Equal $b['status'] 'Red')) { continue }
        if ($evidence -and (Test-Equal $b['status'] 'Green')) { continue }
        $e.Add("${at}.status: 不可由 $($a['status']) 改成 $($b['status'])$why；轉 Green 需要 story-evidence 標籤")
      }
      elseif ($spec) { continue }
      elseif (Test-Equal $k 'tests') {
        if (-not ($mine -or $evidence)) { $e.Add("${at}.tests: 一般 Task PR 不可修改$why") }
        elseif (-not (Test-TestsKept $a['tests'] $b['tests'])) { $e.Add("${at}.tests: 只能增加，不可修改或刪除舊的") }
      }
      else { $e.Add("${at}.${k}: 修改情境內容需要 spec-change 標籤") }
    }
  }
}
function Add-NewCardError([string]$cid, $n, [bool]$mine, $om, [bool]$spec, $e) {
  if ($mine) {
    if (-not $spec) {
      $own = New-NameSet @(if (IsArr $n['scenarioIds']) { $n['scenarioIds'] })
      foreach ($t in $om.Values) {
        if (-not (Test-Equal $t['level'] 'Task') -or -not (IsArr $t['scenarioIds'])) { continue }
        foreach ($sid in $t['scenarioIds']) { if ($own.Remove([string]$sid)) { $e.Add("${cid}.scenarioIds: $sid 已屬於 $($t['id'])，新增的 Task 要列出它需要 spec-change 標籤") } }
      }
    }
    foreach ($k in 'approvedBy', 'completedAt', 'bdd') { if (Has $n $k) { $e.Add("${cid}: 新增的 Task 不可有欄位 $k") } }
    if (-not (Has $n 'parentId') -or -not $om.Contains([string]$n['parentId'])) { $e.Add("${cid}: 新增的 Task 的 parentId 必須是 base 看板已有的卡片") }
    return
  }
  if (-not $spec) { $e.Add("${cid}: 一般 Task PR 不可新增自己以外的卡片（後續工單需要 spec-change 標籤）"); return }
  if (-not (Test-In $n['level'] 'Task', 'Story', 'Epic')) { $e.Add("${cid}: 不可新增 $($n['level']) 卡") }
  if (-not (Test-In $n['status'] 'Backlog', 'Todo')) { $e.Add("${cid}: 新卡的 status 必須是 Backlog 或 Todo") }
  $waiting = (Test-Equal $n['light'] 'Red') -and "$($n['lightReason'])".StartsWith('待決策：', [StringComparison]::Ordinal)
  if (-not (Test-Equal $n['light'] 'Gray') -and -not $waiting) { $e.Add("${cid}: 新卡的 light 必須是 Gray（待決策的卡可用 Red）") }
  foreach ($k in 'tdd', 'ci') { if (-not (Test-Equal $n[$k] 'None')) { $e.Add("${cid}: 新卡的 $k 必須是 None") } }
  foreach ($k in 'approvedBy', 'prUrl', 'startedAt', 'completedAt') { if (Has $n $k) { $e.Add("${cid}: 新卡不可有欄位 $k") } }
  foreach ($s in @(if (IsArr $n['bdd']) { $n['bdd'] })) { if ((IsObj $s) -and -not (Test-Equal $s['status'] 'None')) { $e.Add("${cid} 的 bdd[$($s['id'])]: 新情境的 status 必須是 None") } }
}
function Test-BoardTaskScope($old, $new, [string]$id, [bool]$spec, [bool]$evidence) {
  $e = [Collections.Generic.List[string]]::new()
  if (-not (Test-Readable $old $new)) { return @('Task PR 無法讀取 base 或 head 的 items') }
  Add-TopLevelError $old $new 'Task PR' $e
  $om = Get-CardMap $old['items']; $nm = Get-CardMap $new['items']; $task = $nm[$id]
  if (-not $task) { return @("${id}: head 看板沒有這張 Task") }
  # 新增的 Task 不可動用已屬於別張 Task 的情境（要 spec-change，見 Add-NewCardError），所以這些不算它的
  $own = New-NameSet @(if (IsArr $task['scenarioIds']) { $task['scenarioIds'] }); $parent = [string]$task['parentId']
  if (-not $om.Contains($id) -and -not $spec) {
    foreach ($t in $om.Values) { if ((Test-Equal $t['level'] 'Task') -and (IsArr $t['scenarioIds'])) { foreach ($sid in $t['scenarioIds']) { [void]$own.Remove([string]$sid) } } }
  }
  foreach ($cid in $om.Keys) { if (-not $nm.Contains($cid)) { $e.Add("${cid}: Task PR 不可刪除卡片") } }
  foreach ($cid in $nm.Keys) {
    $n = $nm[$cid]; $mine = Test-Equal $cid $id
    if (-not $om.Contains($cid)) { Add-NewCardError $cid $n $mine $om $spec $e; continue }
    $o = $om[$cid]
    if (Test-Same $o $n) { continue }
    $diff = Get-ChangedField $o $n
    if (-not $diff.Count) { $e.Add("${cid}: 內容不同，但找不到改了哪個欄位"); continue }
    if ($mine -and (Test-Equal $o['status'] 'Done')) { $e.Add("${cid}: base 的狀態是 Done，不可再修改") }
    $story = Test-Equal $o['level'] 'Story'
    $related = $story -and ((Test-Equal $cid $parent) -or @($o['bdd'] | Where-Object { (IsObj $_) -and $own.Contains([string]$_['id']) }).Count)
    foreach ($k in $diff) {
      if ((Test-Equal $k 'notes') -or ($mine -and (Test-Equal $k 'history'))) {
        if (-not ($mine -or $related -or $spec -or ($story -and $evidence))) { $e.Add("${cid}.${k}: 不是對應的 Task，一般 Task PR 不可修改") }
        elseif (-not (Test-Appended $o[$k] $n[$k])) { $e.Add("${cid}.${k}: 只能接在最後面，不可修改、刪除或插入舊紀錄之間") }
        continue
      }
      if ($mine -and (Test-In $k 'status', 'light', 'tdd', 'ci', 'updatedAt', 'startedAt', 'lightReason', 'prUrl')) { continue }
      if ($story -and (Test-Equal $k 'bdd')) { Add-ScenarioError $cid $o['bdd'] $n['bdd'] $own $spec $evidence $e; continue }
      if ((Test-Equal $k 'updatedAt') -and ($related -or $spec -or ($story -and $evidence))) { continue }
      if ($spec -and (Test-In $o['level'] 'Task', 'Story', 'Epic')) {
        if ((Test-In $k 'title', 'estimate') -and -not (Test-Equal $o['status'] 'Done')) { continue }
        if ((Test-In $k 'scenarioIds', 'parentId') -and (Test-In $o['status'] 'Backlog', 'Todo')) { continue }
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
    if ($o -and -not $diff.Count) { $e.Add("${cid}: 內容不同，但找不到改了哪個欄位"); continue }
    if (-not (Test-Equal $n['level'] 'Deployment') -or ($o -and -not (Test-Equal $o['level'] 'Deployment'))) { $e.Add("${cid}: 發版 PR 只可新增或修改 Deployment 卡" + $(if ($diff.Count) { '（改了：' + ($diff -join ', ') + '）' })); continue }
    foreach ($k in $diff) { if ((Test-In $k 'notes', 'history') -and -not (Test-Appended $o[$k] $n[$k])) { $e.Add("${cid}.${k}: 只能接在最後面，不可修改、刪除或插入舊紀錄之間") } }
  }
  return @($e | Select-Object -First 30)
}
