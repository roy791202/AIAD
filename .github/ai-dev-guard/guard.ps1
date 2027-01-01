<#
 CI Guard（第 3 層強制）：GitHub Actions 在 pull_request 時執行。PowerShell 7（ubuntu-latest 內建 pwsh）。
 檢查：board.json 規則、PR 對應的 Task 卡片（In Review + TDD Green + 涵蓋情境 Green）；沒有 Task 對應時，
       標題含 Story ID 的 Story 驗收 PR（只可改 docs/board.json，以 Test-StoryAcceptance 對 base 檢查：Story 由未送審移到 In Review、
       base 時 bdd 全 Green 且子孫卡全 Done、其他卡片不可變；沒有 BASE_SHA 就失敗）；有 board-closeout 標籤時
       改為結案模式（只可改 docs/board.json，以 Test-BoardCloseout 檢查，不做卡片對應）、
       對應到 Task 且改到看板以外檔案的 PR 只可改自己的卡與自己涵蓋的情境，release/、hotfix/ 分支只可改 Deployment 卡（board-scope.ps1）、
       .feature 修改需 spec-change 標籤、強制機制檔案（含 .github/ai-dev-guard/、scripts/、tools/skills/、各層 .gitattributes 與 pytest 設定檔）需 guard-change 標籤、
       不可新增略過的測試、版本與 CHANGELOG（有佈署或版本變更時）。測試本身在 workflow 的 tests job 跑。
 環境變數：BOARD_PATH（預設 docs/board.json）、BASE_SHA、PR_TITLE、HEAD_REF、PR_LABELS（逗號分隔）
#>
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'validate-board.ps1') -Library
. (Join-Path $PSScriptRoot 'board-scope.ps1')
$errs = [Collections.Generic.List[string]]::new(); $warns = [Collections.Generic.List[string]]::new()
$board = if ($env:BOARD_PATH) { $env:BOARD_PATH } else { 'docs/board.json' }
$base = $env:BASE_SHA; $title = "$env:PR_TITLE"; $ref = "$env:HEAD_REF"
$labels = @("$env:PR_LABELS" -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
function G([string[]]$a) { $o = & git @a 2>$null; if ($LASTEXITCODE -ne 0) { return $null }; return ($o -join "`n") }
function Note($m) { Write-Host "::error::$m"; $errs.Add($m) }

# 1) board.json
$d = $null
if (-not (Test-Path -LiteralPath $board)) { Note "找不到 $board（可用 BOARD_PATH 指定）" }
else {
  try { $raw = [IO.File]::ReadAllText($board); $d = Read-BoardJson $raw; foreach ($x in @(Test-BoardFieldNames $raw)) { Note "${board}：$x" } } catch { Note "$board 無法解析：$($_.Exception.Message)" }
  if ($d) { foreach ($x in @(Test-Board $d)) { Note "${board}：$x" }
    if ($base) { $ot = G @('show', "${base}:$board"); if ($ot) { try { foreach ($x in @(Test-BoardBookkeeping (Read-BoardJson $ot) $d)) { Note "${board}：$x" } } catch {} } } }
}
# 檔名照原樣（-z）；搬移的檔案新舊位置都算。算不出來就不通過。
$changed = @()
if ($base) {
  $names = G @('diff', '-z', '--name-only', '--no-renames', '--no-relative', "$base...HEAD")
  if ($null -eq $names) { Note '無法算出 PR 的變更檔案（BASE_SHA 不可用）' }
  $changed = @("$names" -split "`0" | Where-Object { $_ })
}

# 模式判斷：board-closeout 標籤（由 Owner 加上）＝結案 PR。標籤在但改了看板以外的檔案 → 失敗，不退回一般模式。
$closeout = 'board-closeout' -cin $labels
if ($closeout) {
  $boardRel = $board -replace '\\', '/'
  $other = @($changed | Where-Object { $_ -cne $boardRel })
  if ($other.Count) { Note ("board-closeout PR 只能修改 ${boardRel}（另改了：" + ($other -join ', ') + '）') }
  elseif (-not $base) { Note 'board-closeout 需要 BASE_SHA 才能比對 base 的看板' }
  elseif ($d) {
    $ot = G @('show', "${base}:$board")
    if (-not $ot) { Note "board-closeout 讀不到 base 的 $board" }
    else { try { foreach ($x in @(Test-BoardCloseout (Read-BoardJson $ot) $d)) { Note $x } } catch { Note "board-closeout 無法比對看板：$($_.Exception.Message)" } }
  }
}

# 變更範圍的比對基準：CI 檢查的是「目標分支＋PR」的合併 commit，第一個父 commit 就是實際的目標分支，
# main 已前進時也不會把別人的變更算進來。不是這種 commit 時用 BASE_SHA，它必須是 HEAD 的祖先。
function Get-ScopeBase {
  if (-not $base) { return $null }
  $ids = @("$(G @('rev-list', '--parents', '-n', '1', 'HEAD'))" -split ' ')
  if ($ids.Count -eq 3 -and $env:GITHUB_BASE_REF) {
    $onTarget = $null -ne (G @('merge-base', '--is-ancestor', $ids[1], "refs/remotes/origin/$env:GITHUB_BASE_REF"))
    if ($onTarget -and $null -ne (G @('merge-base', '--is-ancestor', $base, $ids[1]))) { return $ids[1] }
  }
  if ($null -ne (G @('merge-base', '--is-ancestor', $base, 'HEAD'))) { return $base }
  return $null
}
# $check 收到 base 看板，回傳錯誤清單。讀不到或比對不了就不通過。
function Test-Scope([string]$what, [scriptblock]$check) {
  $from = Get-ScopeBase
  if (-not $from) { Note "$what 需要可用的 BASE_SHA 才能比對 base 的看板"; return }
  $ot = G @('show', "${from}:$($board -replace '\\', '/')")
  if (-not $ot) { Note "$what 讀不到 base 的 $board"; return }
  try { foreach ($x in @(& $check (Read-BoardJson $ot))) { Note $x } } catch { Note "$what 無法比對 base 的看板：$($_.Exception.Message)" }
}

# 2) PR 對應的 Task 卡片；沒有 Task 時才對應標題裡的 Story（Story 驗收 PR）。結案模式不做卡片對應
$isRelease = $ref -match '^(release|hotfix)/'
if ($d -and $isRelease -and -not $closeout) { Test-Scope '發版 PR' { param($old) Test-BoardReleaseScope $old $d } }
if ($d -and -not $isRelease -and -not $closeout) {
  $tasks = @($d['items'] | Where-Object { (IsObj $_) -and $_['level'] -ceq 'Task' })
  # 標題中的卡片 ID：前後可接空白、[ ] ( ) , / :；大小寫須相符（Task 與 Story 共用）
  $idRe = { param($id) '(^|[\s\[(,/:])' + [regex]::Escape($id) + '([\s\]),/:]|$)' }
  # 一個 PR 只對應一張 Task；分支與標題都有時必須是同一張。分支符合多張時（ID 是另一張的開頭）取最長的。
  $byRef = @($tasks | Where-Object { $ref -like "feature/$($_['id'])-*" } | Sort-Object { $_['id'].Length } -Descending)
  $byTitle = @($tasks | Where-Object { $title -cmatch (& $idRe $_['id']) })
  $card = if ($byTitle.Count) { $byTitle[0] } elseif ($byRef.Count) { $byRef[0] } else { $null }
  if ($byTitle.Count -gt 1) { Note ('PR 標題對應到多張 Task，只能有一張：' + (@($byTitle | ForEach-Object { $_['id'] }) -join ', ')) }
  elseif ($byTitle.Count -and $byRef.Count -and @($byRef | ForEach-Object { $_['id'] }) -cnotcontains $card['id']) { Note "PR 標題對應 $($card['id'])，分支對應 $($byRef[0]['id'])，必須是同一張 Task" }
  # Story 驗收 PR：沒有 Task 對應時才看標題裡的 Story ID（可列多個）；條件看 base 看板，由 Test-StoryAcceptance 檢查
  $stories = @()
  if (-not $card) { $stories = @($d['items'] | Where-Object { (IsObj $_) -and $_['level'] -ceq 'Story' -and $title -cmatch (& $idRe $_['id']) }) }
  if (-not $card -and $stories.Count) {
    $boardRel = $board -replace '\\', '/'
    $other = @($changed | Where-Object { $_ -cne $boardRel })
    if ($other.Count) { Note ("Story 驗收 PR 只能修改 ${boardRel}（另改了：" + ($other -join ', ') + '）') }
    if (-not $base) { Note 'Story 驗收 PR 需要 BASE_SHA 才能比對 base 的看板' }
    else {
      $ot = G @('show', "${base}:$board")
      if (-not $ot) { Note "Story 驗收 PR 讀不到 base 的 $board" }
      else { try { foreach ($x in @(Test-StoryAcceptance (Read-BoardJson $ot) $d @($stories | ForEach-Object { [string]$_['id'] }))) { Note $x } } catch { Note "Story 驗收 PR 無法比對看板：$($_.Exception.Message)" } }
    }
    foreach ($st in $stories) { Write-Host "對應 Story 卡片：$($st['id']) $($st['title'])" }
  }
  elseif (-not $card) { Note "PR 沒有對應的 Task 卡片：分支要叫 feature/<task-id>-<slug>，或 PR 標題要包含 Task ID（Story 驗收 PR 則標題要包含 Story ID；目前分支 $ref）" }
  else {
    $id = $card['id']
    if ($card['status'] -cne 'In Review') { Note "$id 的狀態是 $($card['status'])，PR 送審時必須是 In Review（結案 PR 需由 Owner 加 board-closeout 標籤）" }
    if ($card['tdd'] -cne 'Green') { Note "$id 的 TDD 不是 Green" }
    $sc = @{}; foreach ($it in $d['items']) { if ((IsObj $it) -and (IsArr $it['bdd'])) { foreach ($s in $it['bdd']) { $sc[[string]$s['id']] = $s['status'] } } }
    foreach ($s in @($card['scenarioIds'])) { if ($s -and $sc[[string]$s] -cnotin 'Red','Green') { Note "$id 涵蓋的 BDD 情境 $s 尚未寫測試（需 Red 或 Green）；情境 Green 由獨立驗收／Story 驗收 PR 確認" } }
    if (-not @($card['scenarioIds']).Count) { $warns.Add("$id 沒有列出 scenarioIds") }
    # 只改看板（變更檔案剛好只有 docs/board.json，決策 B）時，加做 base 比對（D2、D3）；其他 PR 改用 Test-BoardTaskScope。
    # 缺 BASE_SHA 就無法算出變更檔案，也就無法排除「只改看板」的攻擊 → fail-closed（比照 closeout／Story 路徑），
    # 不可退回只看 status/tdd 的舊檢查。$boardOnly 一律從已填好的 $changed 判斷（$base 存在時才非空）。
    $boardRel = $board -replace '\\', '/'
    if (-not $base) { Note '只改看板的 PR 需要 BASE_SHA 才能比對 base 的看板' }
    else {
      $boardOnly = $changed.Count -and -not @($changed | Where-Object { $_ -cne $boardRel }).Count
      if ($boardOnly) {
        $ot = G @('show', "${base}:$board")
        if (-not $ot) { Note "只改看板的 PR 讀不到 base 的 $board" }
        else { try { foreach ($x in @(Test-BoardTaskUpdate (Read-BoardJson $ot) $d $id)) { Note $x } } catch { Note "只改看板的 PR 無法比對看板：$($_.Exception.Message)" } }
      }
      else { Test-Scope 'Task PR' { param($old) Test-BoardTaskScope $old $d $id ('spec-change' -in $labels) ('story-evidence' -in $labels) } }
    }
    Write-Host "對應卡片：$id $($card['title'])"
  }
}
# 3) 變更檔案
$feat = @($changed | Where-Object { $_ -match '\.feature$' })
if ($feat.Count -and 'spec-change' -notin $labels) { Note ("修改了 BDD 情境（" + ($feat -join ', ') + "），需要核准者加上 spec-change 標籤，並經 CODEOWNERS 審查") }
$prot = @($changed | Where-Object { $_ -match '^(\.ai-hooks/|\.githooks/|\.github/workflows/|\.github/ai-dev-guard/|\.cursor/hooks\.json$|\.claude/settings|scripts/|tools/skills/)|(^|/)(\.gitattributes|conftest\.py|\.?pytest\.(ini|toml)|tox\.ini|setup\.cfg|pyproject\.toml)$' })
if ($prot.Count -and 'guard-change' -notin $labels) { Note ("修改了強制機制檔案（" + ($prot -join ', ') + "），需要 guard-change 標籤與 CODEOWNERS 審查") }
# 4) 不可新增略過的測試；共用詞法檢查不把引號中的審查證據當可執行程式。
if ($base) {
  $disableOutput = & python -I scripts/check_added_test_disables.py --base $base 2>&1
  if ($LASTEXITCODE -ne 0) { Note ("測試停用檢查失敗：" + ($disableOutput -join ' ')) }
}
# 5) 版本與 CHANGELOG
$verFiles = @($changed | Where-Object { $_ -match '(^|/)(Cargo\.toml|package\.json|tauri\.conf\.json)$' })
$deployChanged = $false
if ($d -and $base) { $ot = G @('show', "${base}:$board"); $oldIds = @{}
  if ($ot) { try { $od = Read-BoardJson $ot; foreach ($it in $od['items']) { if ((IsObj $it) -and $it['level'] -ceq 'Deployment') { $oldIds[[string]$it['id']] = ($it | ConvertTo-Json -Depth 8 -Compress) } } } catch {} }
  foreach ($it in $d['items']) { if ((IsObj $it) -and $it['level'] -ceq 'Deployment' -and $oldIds[[string]$it['id']] -ne ($it | ConvertTo-Json -Depth 8 -Compress)) { $deployChanged = $true } } }
function Get-Versions([string]$rev) {
  $v = [ordered]@{}
  foreach ($c in 'src-tauri/Cargo.toml', 'Cargo.toml') { $t = if ($rev) { G @('show', "${rev}:$c") } elseif (Test-Path $c) { Get-Content $c -Raw } else { $null }; if ($t -and $t -match '(?ms)^\[package\][^\[]*?^version\s*=\s*"([^"]+)"') { $v[$c] = $Matches[1]; break } }
  $t = if ($rev) { G @('show', "${rev}:package.json") } elseif (Test-Path 'package.json') { Get-Content 'package.json' -Raw } else { $null }; if ($t -and $t -match '"version"\s*:\s*"([^"]+)"') { $v['package.json'] = $Matches[1] }
  foreach ($c in 'src-tauri/tauri.conf.json', 'tauri.conf.json') { $t = if ($rev) { G @('show', "${rev}:$c") } elseif (Test-Path $c) { Get-Content $c -Raw } else { $null }; if ($t -and $t -match '"version"\s*:\s*"([^"]+)"') { $v[$c] = $Matches[1]; break } }
  $v
}
$now = Get-Versions ''
if (@($now.Values | Select-Object -Unique).Count -gt 1) { Note ('版本號不一致：' + (($now.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join '、')) }
if ($isRelease -or $deployChanged) {
  if (-not ($changed | Where-Object { $_ -match '(^|/)CHANGELOG\.md$' })) { Note '這是發版／佈署相關的 PR，必須更新 CHANGELOG.md' }
  if ($base -and $now.Count) { $was = Get-Versions $base; $a = @($was.Values)[0]; $b = @($now.Values)[0]
    if ($a -and $b -and $a -eq $b) { Note "發版 PR 必須升版號（目前仍是 $b）" } }
}
foreach ($w in $warns) { Write-Host "::warning::$w" }
if ($errs.Count) { Write-Host "AI Dev Guard 未通過：$($errs.Count) 項"; exit 1 }
Write-Host 'AI Dev Guard 通過'; exit 0
