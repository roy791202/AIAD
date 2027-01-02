<#
 看板的格式與變更範圍（PD-GUARD-BOARD-SCOPE-01；Owner 2027-01-01 定案）。只有 guard.ps1 載入，要先載入 validate-board.ps1。
   Read-BoardFile          每一種 PR 的第一步：整個看板要符合下面的表，表上沒有的一律是錯誤；有錯誤時不做其他檢查
   Test-BoardIds           ID 的大小寫要和 base 相同
   Find-PrTask             標題與分支對應到哪一張 Task
   Test-BoardTaskScope     對應到 Task 的 PR：只可改自己的卡與自己涵蓋的情境
   Test-BoardReleaseScope  release/、hotfix/ 分支：只可改 Deployment 卡
   Test-BoardExact         只改看板的 PR：沒有列出的變更也要逐字相同
 不讀 git 與環境變數；錯誤以字串清單回傳，空＝通過。規則說明見 roles-and-gates.md。
 看板的值只用 Test-Equal、Test-In 與 Ordinal 的集合比對，不用 PowerShell 的比較運算子（測試會檢查）。
 字典的名稱與內容一律用 Get-Name、Get-Entry，不讀字典的屬性（.Keys、.Values、.Count 等），因為同名的項目會先被取到。
#>

# 兩個都是字串而且逐字相同；清單、數字等一律不相同
function Test-Equal($a, $b) { ($a -is [string]) -and ($b -is [string]) -and [string]::Equals($a, $b, [StringComparison]::Ordinal) }
function Test-In($value, $list) { ($value -is [string]) -and [Array]::IndexOf([string[]]@($list), $value) -ge 0 }
function New-NameSet($list) {
  $set = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
  foreach ($x in $list) { [void]$set.Add([string]$x) }
  , $set
}
function New-NameMap([switch]$AnyCase) { , [Collections.Generic.Dictionary[string, object]]::new($(if ($AnyCase) { [StringComparer]::OrdinalIgnoreCase } else { [StringComparer]::Ordinal })) }
# 字典的所有名稱、所有內容
function Get-Name($map) { if (IsObj $map) { foreach ($entry in $map.GetEnumerator()) { $entry.Key } } }
function Get-Entry($map) { if (IsObj $map) { foreach ($entry in $map.GetEnumerator()) { , $entry.Value } } }

# --- 看板的格式 ---
# 每一列：名稱，後面是「欄位=種類」，! 必填，? 可以是 null。種類：text、number、free（物件，內容不限）；
# id 自己的 ID；card、scenario 要是已有的 ID；大寫是固定選項；[x] 是 x 的清單；其他名稱是這張表的另一列。
# 新增欄位時改這裡（測試會和 validate-board.ps1 與真實看板比對）。
$script:SHAPES = New-NameMap; $script:MUST = New-NameMap
$refs = New-NameSet @('card', 'scenario'); $texts = New-NameSet @('text'); $names = New-NameSet @('id', 'level'); $owns = New-NameSet @('id', 'bdd')
$tables = New-NameSet @('item', 'bdd', 'notes', 'history', 'estimate')
foreach ($row in @'
board version=number! project=text! updatedAt=text! items=[item]! migration=free
item id=id! level=LEVEL! title=text! parentId=card? status=STATUS! light=LIGHT! lightReason=text
item createdAt=text updatedAt=text startedAt=text completedAt=text approvedBy=text owner=text role=text sprint=text
item tdd=TDD ci=CI prUrl=text estimate=estimate hours=number scenarioIds=[scenario] bdd=[bdd]
item notes=[notes] history=[history] remark=text acceptance=[text] legacyTask=free
item version=text releaseType=RELEASE environment=ENVIRONMENT strategy=STRATEGY rolloutPercent=number healthChecks=HEALTH
item rollbackPlan=text rollbackRef=text gitRef=text commitSha=text changelogUrl=text buildUrl=text
item featureFlags=[text] includes=[card] deployedAt=text
estimate storyPoints=number hours=number
bdd id=id! title=text! given=text when=text then=text test=text tests=[text] status=TDD!
notes at=text by=text text=text!
history at=text! from=text to=text by=text note=text text=text
'@ -split '\r?\n') {
  $name, $fields = $row.Split(' ')
  if (-not $script:SHAPES.ContainsKey($name)) { $script:SHAPES[$name] = [hashtable]::new([StringComparer]::Ordinal); $script:MUST[$name] = [Collections.Generic.List[string]]::new() }
  foreach ($f in $fields) {
    $field, $kind = $f.Split('=')
    $word = $kind.Trim([char[]]'!?[]'); $list = $kind.StartsWith('[')
    # text、ref、shape、names、own 是常用的判斷，先算好
    $script:SHAPES[$name][$field] = @{
      kind = $word; list = $list; null = $kind.EndsWith('?'); text = -not $list -and $texts.Contains($word); ref = $refs.Contains($word)
      shape = $tables.Contains($word); names = $names.Contains($field); own = $owns.Contains($field)
    }
    if ($kind.EndsWith('!')) { $script:MUST[$name].Add($field) }
  }
}
# 卡片 ID 會當作字典的名稱，所以不可和字典自己的屬性同名（Keys、Values、Count 等，不分大小寫）
$script:RESERVED = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($type in [Collections.Specialized.OrderedDictionary], [Collections.Hashtable], [Collections.Generic.Dictionary[string, object]]) { foreach ($p in $type.GetProperties()) { [void]$script:RESERVED.Add($p.Name) } }
# 固定選項來自 validate-board.ps1；STATUS 依 level 選用
$script:OPTIONS = New-NameMap
$script:OPTIONS['LEVEL'] = $script:LEVELS; $script:OPTIONS['STATUS'] = $script:COLS; $script:OPTIONS['STATUS Deployment'] = $script:DSTAT
$script:OPTIONS['LIGHT'] = $script:LIGHTS; $script:OPTIONS['TDD'] = $script:TDD; $script:OPTIONS['CI'] = $script:CI
$script:OPTIONS['RELEASE'] = $script:RTYPES; $script:OPTIONS['ENVIRONMENT'] = $script:ENVS; $script:OPTIONS['STRATEGY'] = $script:STRATS; $script:OPTIONS['HEALTH'] = $script:HEALTH
foreach ($name in @(Get-Name $script:OPTIONS)) { $script:OPTIONS[$name] = New-NameSet $script:OPTIONS[$name] }

$script:OBJECT = [System.Text.Json.JsonValueKind]::Object; $script:ARRAY = [System.Text.Json.JsonValueKind]::Array; $script:STRING = [System.Text.Json.JsonValueKind]::String
$script:NUMBER = [System.Text.Json.JsonValueKind]::Number; $script:NOTHING = [System.Text.Json.JsonValueKind]::Null

# $ctx：errors；ids（card、scenario 各一份，不分大小寫）；refs 最後才查，因為被參照的可能在後面
function Add-ShapeError($el, [string]$shape, [string]$where, $ctx) {
  if (-not $script:OBJECT.Equals($el.ValueKind)) { $ctx.errors.Add("${where}: 必須是物件"); return }
  $fields = $script:SHAPES[$shape]; $level = ''; $card = $where; if (Test-Equal $shape 'bdd') { $where = "$card 的 bdd[?]" }
  $rest = [Collections.Generic.List[object]]::new()
  $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase); $twice = $null
  foreach ($p in $el.EnumerateObject()) {
    $name = $p.Name; $value = $p.Value; $field = $fields[$name]
    if (-not $seen.Add($name)) { $twice = $name }
    if ($field.text -and $script:STRING.Equals($value.ValueKind)) { continue }
    if ($field.names -and $script:STRING.Equals($value.ValueKind)) {
      if ($field.own) { $where = if (Test-Equal $shape 'bdd') { "$card 的 bdd[$($value.GetString())]" } else { $value.GetString() } } else { $level = $value.GetString() }
    }
    $rest.Add(@{ name = $name; value = $value; field = $field })
  }
  if ($null -ne $twice) { $ctx.errors.Add("${where}: 欄位名稱重複：$twice") }
  foreach ($name in $script:MUST[$shape]) { if (-not $seen.Contains($name)) { $ctx.errors.Add("${where}: 缺少欄位 $name") } }
  foreach ($p in $rest) {
    $name = $p.name; $value = $p.value; $field = $p.field; $at = "${where}.${name}"
    if (-not $field) {
      $known = @(Get-Name $fields | Where-Object { [string]::Equals($_, $name, [StringComparison]::OrdinalIgnoreCase) })
      $ctx.errors.Add($(if ($known.Count) { "${where}: 欄位名稱 $name 要寫成 $($known[0])" } else { "${where}: 沒有這個欄位：$name（新增欄位要先改 board-scope.ps1 的表）" })); continue
    }
    if (-not $field.list) { Add-ValueError $value $field $at $shape $level $where $ctx; continue }
    if (-not $script:ARRAY.Equals($value.ValueKind)) { $ctx.errors.Add("${at}: 必須是清單"); continue }
    $once = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($x in $value.EnumerateArray()) {
      if ($field.shape -and -not $script:OBJECT.Equals($x.ValueKind)) { $ctx.errors.Add("${at}: 每一項都必須是物件"); continue }
      if ($field.shape) { Add-ShapeError $x $field.kind $(if ($field.own) { $where } else { $at }) $ctx; continue }
      Add-ValueError $x $field $at $shape $level $where $ctx
      if ($field.ref -and $script:STRING.Equals($x.ValueKind) -and -not $once.Add($x.GetString())) { $ctx.errors.Add("${at}: $($x.GetString()) 列了兩次") }
    }
  }
}
function Add-ValueError($value, $field, [string]$at, [string]$shape, [string]$level, [string]$where, $ctx) {
  $type = $value.ValueKind; $kind = $field.kind
  if ($field.null -and $script:NOTHING.Equals($type)) { return }
  if ($field.shape) { Add-ShapeError $value $kind $at $ctx; return }
  if (Test-Equal $kind 'number') { if (-not $script:NUMBER.Equals($type)) { $ctx.errors.Add("${at}: 必須是數字") } else { Add-NumberError $value $at $ctx }; return }
  if (Test-Equal $kind 'free') { if ($script:OBJECT.Equals($type)) { Add-FreeError $value $at $ctx } else { $ctx.errors.Add("${at}: 必須是物件") }; return }
  if (-not $script:STRING.Equals($type)) { $ctx.errors.Add("${at}: 必須是文字"); return }
  if (Test-Equal $kind 'text') { return }
  $text = $value.GetString()
  if ($field.ref) { $ctx.refs.Add(@{ kind = $kind; id = $text; at = $at }); return }
  if (Test-Equal $kind 'id') {
    if (-not [regex]::IsMatch($text, '\A[A-Za-z0-9._-]+\z')) { $ctx.errors.Add("${at}: id 格式錯誤"); return }
    if ($script:RESERVED.Contains($text) -and (Test-Equal $shape 'item')) { $ctx.errors.Add("${text}.id: 這個名稱保留給程式，不可當作卡片 ID"); return }
    $all = $ctx.ids[$(if (Test-Equal $shape 'bdd') { 'scenario' } else { 'card' })]
    if ($all.ContainsKey($text)) { $ctx.errors.Add("${at}: ID 重複（不分大小寫）：$($all[$text])、$text") } else { $all[$text] = $text }
    return
  }
  $options = $script:OPTIONS[$(if ((Test-Equal $kind 'STATUS') -and (Test-Equal $level 'Deployment')) { 'STATUS Deployment' } else { $kind })]
  if (-not $options.Contains($text)) { $ctx.errors.Add("${at}: 必須完全等於 " + ($options -join '/') + ' 其中之一') }
}
# 讀進來以後會四捨五入的數字無法逐字比對，所以最多 15 位，而且不用指數
function Add-NumberError($el, [string]$at, $ctx) {
  if (-not [regex]::IsMatch($el.GetRawText(), '\A-?(?=(?:\.?[0-9]){1,15}\z)[0-9]+(\.[0-9]+)?\z')) { $ctx.errors.Add("${at}: 數字最多 15 位，不可用指數") }
}
# 內容不限的物件：只查欄位名稱重複與數字
function Add-FreeError($el, [string]$where, $ctx) {
  if ($script:NUMBER.Equals($el.ValueKind)) { Add-NumberError $el $where $ctx; return }
  if ($script:ARRAY.Equals($el.ValueKind)) { foreach ($x in $el.EnumerateArray()) { Add-FreeError $x $where $ctx }; return }
  if (-not ($script:OBJECT.Equals($el.ValueKind))) { return }
  $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
  foreach ($p in $el.EnumerateObject()) {
    if (-not $seen.Add($p.Name)) { $ctx.errors.Add("${where}: 欄位名稱重複：$($p.Name)") }
    Add-FreeError $p.Value $where $ctx
  }
}
# 回傳 @{ board; errors }；有錯誤時 board 是 $null
function Read-BoardFile([string]$path) {
  $ids = New-NameMap; $ids['card'] = New-NameMap -AnyCase; $ids['scenario'] = New-NameMap -AnyCase
  $ctx = [pscustomobject]@{ errors = [Collections.Generic.List[string]]::new(); ids = $ids; refs = [Collections.Generic.List[object]]::new() }
  $board = $null
  try {
    $bytes = [IO.File]::ReadAllBytes($path)
    if ($bytes.Count -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) { throw '必須是 UTF-8，而且沒有 BOM' }
    try { $text = [Text.UTF8Encoding]::new($false, $true).GetString($bytes) } catch { throw '必須是 UTF-8，而且沒有 BOM' }
    $doc = [System.Text.Json.JsonDocument]::Parse($text)
    try {
      if (-not ($script:OBJECT.Equals($doc.RootElement.ValueKind))) { throw '最外層必須是物件' }
      Add-ShapeError $doc.RootElement 'board' '看板' $ctx
    } finally { $doc.Dispose() }
    foreach ($r in $ctx.refs) {
      $same = $null
      if (-not $ids[$r.kind].TryGetValue($r.id, [ref]$same)) { $ctx.errors.Add("$($r.at): $($r.id) 不存在") }
      elseif (-not (Test-Equal $same $r.id)) { $ctx.errors.Add("$($r.at): $($r.id) 要寫成 $same") }
    }
    if (-not $ctx.errors.Count) { $board = Read-BoardJson $text }
  } catch { $ctx.errors.Insert(0, "無法解析：$($_.Exception.Message)"); $board = $null }
  return [pscustomobject]@{ board = $board; errors = @($ctx.errors | Select-Object -First 30) }
}
# 卡片與情境的 ID 和 base 只差大小寫時是錯誤：那不是改名，是另一張卡
function Get-BoardId($board) {
  foreach ($it in $board['items']) { if (IsObj $it) { [string]$it['id']; if (IsArr $it['bdd']) { foreach ($s in $it['bdd']) { if (IsObj $s) { [string]$s['id'] } } } } }
}
function Test-BoardIds($old, $new) {
  $all = New-NameMap -AnyCase
  foreach ($id in (Get-BoardId $old)) { if ($id) { $all[$id] = $id } }
  foreach ($it in $old['items']) { if ((IsObj $it) -and $script:RESERVED.Contains([string]$it['id'])) { "$($it['id']): base 的這個卡片 ID 保留給程式" } }
  $same = $null
  foreach ($id in (Get-BoardId $new)) { if ($all.TryGetValue($id, [ref]$same) -and -not (Test-Equal $same $id)) { "${id}: base 的 ID 是 $same，只差大小寫" } }
}

# --- 對應的 Task ---
# 文字裡寫到的卡片：ID 的英數字部分依序出現就算，不分大小寫，也不管中間和前後是什麼符號；
# 看不見的字元可以夾在任何地方。一張的 ID 是另一張的一部分時，只算較長的那張。
function Find-NamedCard($cards, [string]$text) {
  $text = $text.Normalize([Text.NormalizationForm]::FormKC); $hits = [Collections.Generic.List[object]]::new()
  foreach ($c in $cards) {
    $words = foreach ($word in [regex]::Split($c['id'], '[^A-Za-z0-9]+')) { $word.ToCharArray() -join '[\p{Cf}\p{M}\p{Cc}]*' }
    $name = $words -join '[^A-Za-z0-9]+'
    foreach ($m in [regex]::Matches($text, "(?<![A-Za-z0-9])$name(?![A-Za-z0-9])", [Text.RegularExpressions.RegexOptions]'IgnoreCase, CultureInvariant')) {
      $hits.Add([pscustomobject]@{ card = $c; from = $m.Index; to = $m.Index + $m.Length })
    }
  }
  @($hits | Where-Object { $h = $_; -not @($hits | Where-Object { $_.from -le $h.from -and $_.to -ge $h.to -and ($_.to - $_.from) -gt ($h.to - $h.from) }).Count } | ForEach-Object { $_.card })
}
# 標題中的卡片：ID 前後可接空白、[ ] ( ) , / :；大小寫須相符（Task 與 Story 共用）
function Find-TitleCard($cards, [string]$title, [string]$level) {
  @($cards | Where-Object { (Test-Equal $_['level'] $level) -and [regex]::IsMatch($title, '(^|[\s\[(,/:])' + [regex]::Escape($_['id']) + '([\s\]),/:]|$)') })
}
# 一個 PR 只對應一張 Task：標題優先，其次 feature/<Task ID>-<slug>（符合多張時取最長的 ID）。
# 標題和分支（不論前綴）合起來寫到兩張以上已有的 Task 就拒絕。回傳 @{ card; errors }
function Find-PrTask($cards, [string]$title, [string]$ref) {
  $card = @(Find-TitleCard $cards $title 'Task')[0]
  if (-not $card) {
    foreach ($t in $cards) {
      if (-not (Test-Equal $t['level'] 'Task') -or -not $ref.StartsWith("feature/$($t['id'])-", [StringComparison]::OrdinalIgnoreCase)) { continue }
      if (-not $card -or $t['id'].Length -gt $card['id'].Length) { $card = $t }
    }
  }
  $named = New-NameSet @(@(Find-NamedCard $cards $title) + @(Find-NamedCard $cards $ref) | Where-Object { Test-Equal $_['level'] 'Task' } | ForEach-Object { $_['id'] })
  $errors = @(if ($named.Count -gt 1) { 'PR 的標題和分支只能寫同一張 Task，現在寫了：' + ($named -join ', ') })
  return [pscustomobject]@{ card = $card; errors = $errors }
}

# --- 共用比對 ---
# 內容相同：欄位的先後不算，其餘逐字相同
function ConvertTo-Ordered($v) {
  if (IsObj $v) {
    $m = [Collections.Generic.SortedDictionary[string, object]]::new([StringComparer]::Ordinal)
    foreach ($k in (Get-Name $v)) { $m[[string]$k] = ConvertTo-Ordered $v[$k] }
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
  @((New-NameSet (@(Get-Name $o) + @(Get-Name $n))) | Where-Object { ($o.Contains($_) -xor $n.Contains($_)) -or -not (Test-Same $o[$_] $n[$_]) })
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
  foreach ($sid in (Get-Name $om)) { if (-not $nm.Contains($sid)) { $e.Add("${cid} 的 bdd[$sid]: 不可刪除情境") } }
  foreach ($sid in (Get-Name $nm)) {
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
      foreach ($t in (Get-Entry $om)) {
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
    foreach ($t in (Get-Entry $om)) { if ((Test-Equal $t['level'] 'Task') -and (IsArr $t['scenarioIds'])) { foreach ($sid in $t['scenarioIds']) { [void]$own.Remove([string]$sid) } } }
  }
  foreach ($cid in (Get-Name $om)) { if (-not $nm.Contains($cid)) { $e.Add("${cid}: Task PR 不可刪除卡片") } }
  foreach ($cid in (Get-Name $nm)) {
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
  foreach ($cid in (Get-Name $om)) { if (-not $nm.Contains($cid)) { $e.Add("${cid}: 發版 PR 不可刪除卡片") } }
  foreach ($cid in (Get-Name $nm)) {
    $n = $nm[$cid]; $o = $om[$cid]
    if ($o -and (Test-Same $o $n)) { continue }
    $diff = if ($o) { Get-ChangedField $o $n } else { @() }
    if ($o -and -not $diff.Count) { $e.Add("${cid}: 內容不同，但找不到改了哪個欄位"); continue }
    if (-not (Test-Equal $n['level'] 'Deployment') -or ($o -and -not (Test-Equal $o['level'] 'Deployment'))) { $e.Add("${cid}: 發版 PR 只可新增或修改 Deployment 卡" + $(if ($diff.Count) { '（改了：' + ($diff -join ', ') + '）' })); continue }
    foreach ($k in $diff) { if ((Test-In $k 'notes', 'history') -and -not (Test-Appended $o[$k] $n[$k])) { $e.Add("${cid}.${k}: 只能接在最後面，不可修改、刪除或插入舊紀錄之間") } }
  }
  return @($e | Select-Object -First 30)
}

# --- 只改看板的 PR（結案、Story 驗收、一般） ---
# 這些 PR 的規則在 validate-board.ps1，它的比較不分辨某些字元，所以在這裡補上：
# 舊紀錄要原封不動；欄位只差這種字元時也是變更，一律拒絕。
function Test-BoardExact($old, $new) {
  $e = [Collections.Generic.List[string]]::new()
  if (-not (Test-Readable $old $new)) { return @() }
  $alike = { param($a, $b) -not [string]::Compare((ConvertTo-Json -InputObject $a -Depth 64 -Compress), (ConvertTo-Json -InputObject $b -Depth 64 -Compress), [StringComparison]::InvariantCultureIgnoreCase) }
  foreach ($k in (Get-ChangedField $old $new)) { if (-not (Test-Equal $k 'items') -and (& $alike $old[$k] $new[$k])) { $e.Add("看板.${k}: 有看不出來的變更") } }
  $om = Get-CardMap $old['items']; $nm = Get-CardMap $new['items']
  foreach ($cid in (Get-Name $nm)) {
    if (-not $om.Contains($cid) -or (Test-Same $om[$cid] $nm[$cid])) { continue }
    $o = $om[$cid]; $n = $nm[$cid]
    foreach ($k in (Get-ChangedField $o $n)) {
      if (Test-In $k 'notes', 'history') { if (-not (Test-Appended $o[$k] $n[$k])) { $e.Add("${cid}.${k}: 只能接在最後面，不可修改、刪除或插入舊紀錄之間") } }
      elseif (& $alike $o[$k] $n[$k]) { $e.Add("${cid}.${k}: 有看不出來的變更") }
    }
  }
  return @($e | Select-Object -First 30)
}
