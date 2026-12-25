<#
 AI Dev Skills hooks（Cursor / Claude Code 共用）。Windows PowerShell 5.1 與 PowerShell 7 皆可。
 用法：ai-hook.ps1 -Tool cursor|claude -Event <事件名>，JSON 從 stdin 讀入。
 原則：快速、有上限、失敗不擋路（PreToolUse 除外：無法檢查就擋下）；hook 結果不等於驗收，驗收由獨立代理負責。
#>
param([ValidateSet('cursor','claude')][string]$Tool = 'claude', [string]$Event = '',
  [hashtable]$Shared = $null, [string]$Raw = '')   # 最後兩個由本檔自己使用，見「時限」
$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) } catch {}
$HookDir = $PSScriptRoot
$Root = if ($env:CLAUDE_PROJECT_DIR) { $env:CLAUDE_PROJECT_DIR } elseif ($env:CURSOR_PROJECT_DIR) { $env:CURSOR_PROJECT_DIR } else { Split-Path $HookDir -Parent }

# ---- 設定（.ai-hooks/config.json，可改）----
$Roles = 'viewer','dev-agent','verifier','high-tier','admin'
$Cfg = @{ enabled = $true; blockDangerousShell = $true; protectSecrets = $true; formatOnEdit = $true; guardOnEdit = $true
          stopTests = $false; stopClippy = $false; testTimeoutSec = 300; toolTimeoutSec = 60; logMaxKB = 1024; testCommands = @()
          role = 'dev-agent'; boardPath = 'docs/board.json'; boardGuard = $true; protectSpecs = $true; requireBoardUpdate = $true }
$cfgPath = Join-Path $HookDir 'config.json'
$CfgErrors = @()
if (Test-Path -LiteralPath $cfgPath) {
  # 型別不對（例如 null）的欄位照預設值，不可因此關掉檢查
  try { $j = Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($p in $j.PSObject.Properties) {
          if ($p.Name -like '_*') { continue }
          $was = $Cfg[$p.Name]; $v = $p.Value
          $good = if ($was -is [bool]) { $v -is [bool] } elseif ($was -is [int]) { $v -is [ValueType] -and $v -isnot [bool] -and $v -gt 0 } elseif ($was -is [string]) { $v -is [string] -and $v.Trim() } else { $null -ne $v }
          if ($p.Name -eq 'role' -and $v -notin $Roles) { $good = $false }
          if ($good) { $Cfg[$p.Name] = $v } else { $CfgErrors += $p.Name }
        } } catch { $CfgErrors += '無法解析' }
}
$LogDir = Join-Path $HookDir 'logs'; $StateFile = Join-Path $LogDir 'pending.txt'
if ($env:AI_AGENT_ROLE -and $env:AI_AGENT_ROLE -in $Roles) { $Cfg.role = $env:AI_AGENT_ROLE }   # 由啟動 agent 的人設定，agent 不應自行修改
$Privileged = $Cfg.role -in 'high-tier','admin'

function Write-Log([string]$msg) {
  try {
    New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
    $log = Join-Path $LogDir 'hooks.log'
    if ((Test-Path $log) -and ((Get-Item $log).Length -gt [int]$Cfg.logMaxKB * 1KB)) { Move-Item $log "$log.1" -Force }  # 只留一代，總量有上限
    if ($msg.Length -gt 2000) { $msg = $msg.Substring(0, 2000) + '…' }
    Add-Content -LiteralPath $log -Value ("{0} [{1}/{2}] {3}" -f (Get-Date -Format 'yyyy-MM-dd HH:mm:ss'), $Tool, $Event, $msg) -Encoding UTF8
  } catch {}
}
function Out-Json($o) { $t = $o | ConvertTo-Json -Depth 6 -Compress; if ($Shared) { $Shared.out = $t } else { [Console]::Out.Write($t) } }
function Exit-Hook {
  if ($Shared) { $Shared.done = $true; exit 0 }
  [Console]::Out.Flush(); [Environment]::Exit(0)   # 檢查可能還在跑，不等它
}
function Stop-Unchecked([string]$why) {
  # 檢查沒有做完：PreToolUse 一律擋下，不可當成通過；其他事件只記錄，不擋路
  if ($Tool -eq 'claude' -and $Event -eq 'PreToolUse') {
    Write-Log "deny 無法檢查：$why"
    Out-Json @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = 'deny'; permissionDecisionReason = "AI Dev hook：檢查無法執行，所以先擋下（$why）。不要繞過或停用 hook，請使用者查看 .ai-hooks/logs/hooks.log。" } }
  } else {
    Write-Log "hook 例外：$why"
    if ($Tool -eq 'cursor' -and $Event -like 'before*') { Out-Json @{ permission = 'allow' } }
  }
  Exit-Hook
}

# ---- 時限 ----
# 工具等不到結果就會照常執行，所以 PreToolUse 要在工具的時限之前自己結束：檢查在同一個程序的另一個執行空間跑，超過時限就擋下
$LimitSec = 10
if (-not $Shared) {
  # 工具以 UTF-8 送出；Windows PowerShell 5.1 預設用系統編碼讀，中文會壞掉
  $Raw = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.UTF8Encoding]::new($false)).ReadToEnd()
  if ($Tool -eq 'claude' -and $Event -eq 'PreToolUse') {
    try {
      $Shared = [hashtable]::Synchronized(@{}); $run = [powershell]::Create()
      $null = $run.AddCommand($PSCommandPath).AddParameters(@{ Tool = $Tool; Event = $Event; Shared = $Shared; Raw = $Raw })
      $wait = $run.BeginInvoke(); $ended = $wait.AsyncWaitHandle.WaitOne($LimitSec * 1000)
      if ($ended) { $null = $run.EndInvoke($wait) }
      $answer = $Shared; $Shared = $null
      if (-not $ended) { Stop-Unchecked "超過 $LimitSec 秒" }
      if (-not $answer.done) { Stop-Unchecked '檢查中途停止' }
      if ($answer.out) { [Console]::Out.Write($answer.out) }
    } catch { $Shared = $null; Stop-Unchecked $_.Exception.Message }
    exit 0
  }
}
if ($CfgErrors.Count) { Write-Log "config.json 有問題，照預設值：$($CfgErrors -join '、')" }
if ($Cfg.enabled) {
  # git 在 stderr 的提示不是錯誤：Windows PowerShell 5.1 搭配 Stop 會把它當成例外
  try { . (Join-Path $HookDir 'validate-board.ps1') -Library; $null = Get-Command Test-Board, Read-BoardJson } catch { Stop-Unchecked "載入 validate-board.ps1 失敗：$($_.Exception.Message)" }
}

# ---- 判斷規則 ----
$SecretPath = '(^|[\\/])\.env(\.(?!example$|sample$|template$)[^\\/]+)?$|\.(pem|key|pfx|p12|jks|keystore)$|(^|[\\/])id_(rsa|dsa|ecdsa|ed25519)$|(^|[\\/])(secrets?|credentials)\.(json|ya?ml|toml)$'
$Deny = @(
  @('\brm\s+(-[a-zA-Z]*\s+)*-[a-zA-Z]*[rR][a-zA-Z]*\s+(-[a-zA-Z]+\s+)*(/|~|\*|\$HOME|/\*)(\s|$)', '遞迴刪除根目錄/家目錄/全部檔案'),
  @('\bgit\s+reset\b.*\s--hard\b', 'git reset --hard 會丟失未提交變更'),
  @('\bformat(\.com)?\s+[a-zA-Z]:', '格式化磁碟'),
  @('\b(del|erase)\s+.*\/[sS]\b', 'del /s 遞迴刪除'),
  @('\b(rd|rmdir)\s+.*\/[sS]\b.*\/[qQ]|\b(rd|rmdir)\s+.*\/[qQ]\b.*\/[sS]', 'rd /s /q 靜默遞迴刪除'),
  @('Remove-Item\b.*-Recurse\b.*\s([a-zA-Z]:\\?|\\|/|~|\$HOME|\$env:USERPROFILE)(\s|$|")', '遞迴刪除磁碟根目錄或家目錄'),
  @('\b(curl|wget)\b[^|]*\|\s*(sudo\s+)?(ba|z)?sh\b|\b(iwr|irm|Invoke-WebRequest|Invoke-RestMethod)\b[^|]*\|\s*(iex|Invoke-Expression)\b', '下載後直接執行（curl|sh / iwr|iex）'),
  @('\b(cat|type|more|less|head|tail|Get-Content|gc|bat)\b[^|;&]*(\.env(?!\.(example|sample|template)\b)(\.\w+)?\b|\.pem\b|id_rsa|id_ed25519|secrets?\.(json|ya?ml|toml))', '讀取機密檔（.env/金鑰）')
)
$Ask = @(
  @('\bgit\s+(clean\s+-[a-zA-Z]*f|checkout\s+--\s|restore\s+\.)', '會丟棄本機變更的 git 指令'),
  @('\b(npm|pnpm|yarn)\s+publish\b|\bcargo\s+publish\b', '發布套件'),
  @('\brm\s+(-[a-zA-Z]*\s+)*-[a-zA-Z]*[rR]|Remove-Item\b.*-Recurse', '遞迴刪除'),
  @('\b(DROP|TRUNCATE)\s+(TABLE|DATABASE)\b', '刪除資料表/資料庫'),
  @('\bchmod\s+(-R\s+)?777\b', 'chmod 777')
)
# ---- 看板 ----
# 看板有數百張卡，逐一套用全部規則要數十秒。這裡只檢查這次改到的卡，加上全檔可解析、ID 不重複、
# 改到的卡引用的上層與情境存在；完整規則由 .githooks/check.ps1 與 CI 執行。
function Test-BoardPath([string]$p) { $Cfg.boardGuard -and $p -and (Get-Name $p) -match '(^|/)board\.json$' }
function Start-OldBoard([string]$file) { return @{ head = Start-Show $file 'HEAD'; merge = Start-Show $file 'MERGE_HEAD' } }   # 比對基準；解合併衝突時兩邊都算
function Start-Show([string]$file, [string]$rev) {   # 先在背景讀，與解析同時進行
  # 直接讀輸出：經過 PowerShell 管線要多花好幾秒
  try {
    $full = [IO.Path]::GetFullPath($file)
    $i = [Diagnostics.ProcessStartInfo]::new('git', "show --no-textconv `"${rev}:./$([IO.Path]::GetFileName($full))`"")
    $i.WorkingDirectory = Split-Path $full; $i.UseShellExecute = $false; $i.CreateNoWindow = $true
    $i.RedirectStandardOutput = $true; $i.RedirectStandardError = $true; $i.StandardOutputEncoding = [Text.Encoding]::UTF8
    $p = [Diagnostics.Process]::Start($i); $p.BeginErrorReadLine(); return @{ run = $p; text = $p.StandardOutput.ReadToEndAsync() }
  } catch { return $null }
}
function Get-OldBoard($job) {   # 沒有舊版就空白
  if (-not $job) { return '' }
  $t = $job.text.Result; $job.run.WaitForExit(); if ($job.run.ExitCode -eq 0) { return $t } else { return '' }
}
function ConvertFrom-Net($o) {
  if ($o -is [Collections.IDictionary]) { $h = [ordered]@{}; foreach ($p in $o.GetEnumerator()) { if ($h.Contains($p.Key)) { throw "欄位名稱重複：$($p.Key)" }; $h[$p.Key] = ConvertFrom-Net $p.Value }; return $h }
  if ($o -is [array]) { $a = @(foreach ($x in $o) { ,(ConvertFrom-Net $x) }); return ,$a }
  if ($o -is [int] -or $o -is [long] -or $o -is [decimal]) { return [double]$o }
  return $o
}
function Read-Cards([string]$text) {   # 每張卡先只留原文，要檢查的才轉換
  $r = @{ top = [ordered]@{}; cards = [Collections.Generic.List[object]]::new(); list = $false }
  if ('System.Text.Json.JsonDocument' -as [type]) {
    $root = [System.Text.Json.JsonDocument]::Parse($text).RootElement
    if ($root.ValueKind.ToString() -ne 'Object') { throw '根節點必須是物件' }
    foreach ($p in $root.EnumerateObject()) {
      if ($p.Name -ne 'items') { if ($p.Name -in 'version', 'project', 'updatedAt') { $r.top[$p.Name] = ConvertFrom-JsonElement $p.Value }; continue }
      if ($p.Value.ValueKind.ToString() -ne 'Array') { continue }
      $r.list = $true
      $v = [System.Text.Json.JsonElement]::new()
      foreach ($e in $p.Value.EnumerateArray()) {
        $id = $null; if ($e.ValueKind.ToString() -eq 'Object' -and $e.TryGetProperty('id', [ref]$v)) { $id = $v.ToString() }
        $r.cards.Add(@{ id = $id; raw = $e.GetRawText(); node = $e })
      }
    }
    return $r
  }
  Add-Type -AssemblyName System.Web.Extensions
  $js = [Web.Script.Serialization.JavaScriptSerializer]::new(); $js.MaxJsonLength = [int]::MaxValue
  $root = $js.DeserializeObject($text)
  if ($root -isnot [Collections.IDictionary]) { throw '根節點必須是物件' }
  foreach ($k in 'version', 'project', 'updatedAt') { if ($root.ContainsKey($k)) { $r.top[$k] = ConvertFrom-Net $root[$k] } }
  if ($root.ContainsKey('items') -and $root['items'] -is [array]) {
    $r.list = $true
    foreach ($e in $root['items']) { $r.cards.Add(@{ id = $(if ($e -is [Collections.IDictionary] -and $e.ContainsKey('id')) { [string]$e['id'] }); raw = $js.Serialize($e); node = $e }) }
  }
  return $r
}
function ConvertTo-Card($c) { if ($c.node -is [Collections.IDictionary] -or $c.node -isnot [ValueType]) { return ConvertFrom-Net $c.node }; return ConvertFrom-JsonElement $c.node }
function Test-BoardText([string]$text, $job, [string]$current = '') {
  # 回傳錯誤清單；任何例外都當成錯誤（fail closed）
  # 換行方式不同不算改到
  $oldText = (Get-OldBoard $job.head) -replace "`r`n", "`n"; $mergeText = (Get-OldBoard $job.merge) -replace "`r`n", "`n"
  try { $new = Read-Cards ($text -replace "`r`n", "`n") } catch {
    # 解衝突可以一處一處來；還有衝突標記的檔案 commit 時過不了
    if ($mergeText -and $text -match '(?m)^<<<<<<< ' -and $text -match '(?m)^>>>>>>> ' -and $current -match '(?m)^<<<<<<< ') { return @() }
    return @("board.json 無法解析：$($_.Exception.Message)")
  }
  $errs = @(); $sides = [Collections.Generic.List[object]]::new(); $now = [Collections.Generic.Dictionary[string, object]]::new()
  foreach ($t in $oldText, $mergeText) {
    if (-not $t) { continue }
    $was = [Collections.Generic.Dictionary[string, object]]::new()
    try { foreach ($c in (Read-Cards $t).cards) { if ($c.id) { $was[$c.id] = $c } }; $sides.Add($was) } catch {}
  }
  foreach ($c in $new.cards) { if ($c.id) { if ($now.ContainsKey($c.id)) { $errs += "$($c.id): id 重複" }; $now[$c.id] = $c } }
  if ($errs.Count) { return $errs }
  foreach ($was in $sides) {
    if ($was.Count -and -not $new.cards.Count) { return @('不可刪除全部卡片') }
    if ($Privileged) { continue }
    foreach ($k in $was.Keys) { if (-not $now.ContainsKey($k) -and $was[$k].raw.Contains('Done') -and (Get-V (ConvertTo-Card $was[$k]) 'status') -ceq 'Done') { $errs += "${k}: 開發代理不可刪除已完成（Done）的卡片" } }
  }
  if ($errs.Count) { return @($errs | Select-Object -Unique) }
  $changed = @(foreach ($c in $new.cards) { $same = $false; foreach ($was in $sides) { if ($c.id -and $was.ContainsKey($c.id) -and $was[$c.id].raw -ceq $c.raw) { $same = $true } }; if (-not $same) { $c } })
  $cards = @(foreach ($c in $changed) { ConvertTo-Card $c })
  # 沒改到、但被引用的卡：只放檢查需要的欄位
  $have = [Collections.Generic.HashSet[string]]::new(); foreach ($c in $changed) { if ($c.id) { $null = $have.Add($c.id) } }
  $more = [ordered]@{}
  $stub = { param($c, $bdd) @{ id = $c.id; level = 'Epic'; title = '-'; status = 'Backlog'; light = 'Gray'; bdd = $bdd } }
  foreach ($c in $cards) {
    if (-not (IsObj $c)) { continue }
    $p = [string](Get-V $c 'parentId'); if ($p -and -not $have.Contains($p) -and $now.ContainsKey($p) -and -not $more.Contains($p)) { $more[$p] = & $stub $now[$p] @() }
    foreach ($s in @(Get-V $c 'scenarioIds')) {
      if (-not $s) { continue }
      foreach ($k in $new.cards) {
        if (-not $k.id -or $have.Contains($k.id) -or -not $k.raw.Contains('"bdd"') -or -not $k.raw.Contains("`"$s`"")) { continue }
        $b = Get-V (ConvertTo-Card $k) 'bdd'; if (IsArr $b) { $more[$k.id] = & $stub $k $b }
      }
    }
    if ((Get-V $c 'level') -ceq 'Deployment') { foreach ($k in $new.cards) { if ($k.id -and -not $have.Contains($k.id) -and $k.raw.Contains('"Deployment"')) { $more[$k.id] = ConvertTo-Card $k } } }
  }
  $board = $new.top; if ($new.list) { $board['items'] = [object[]](@($cards) + @($more.Values)) }
  $errs = @(Test-Board $board)
  # 每張改過的卡跟舊版比；解合併衝突時，符合其中一邊就可以
  if (-not $sides.Count) { $sides.Add([Collections.Generic.Dictionary[string, object]]::new()) }
  for ($n = 0; $n -lt $changed.Count; $n++) {
    $first = $null; $one = @{ items = [object[]]@(, $cards[$n]) }; $id = $changed[$n].id
    foreach ($was in $sides) {
      $base = @{ items = [object[]]@(if ($id -and $was.ContainsKey($id)) { , (ConvertTo-Card $was[$id]) }) }
      $e = @(if (-not $Privileged) { Test-BoardRole $base $one $Cfg.role }) + @(Test-BoardBookkeeping $base $one)
      if ($null -eq $first) { $first = $e }; if (-not $e.Count) { $first = $e; break }
    }
    $errs += $first
  }
  return $errs
}
function Get-EditedText($ti, [string]$tool) {   # 算出 Edit / MultiEdit 之後的內容
  $file = [string]$ti.file_path
  if ($tool -eq 'Write') { return [string]$ti.content }
  $cur = if (Test-Path -LiteralPath $file) { [IO.File]::ReadAllText($file) -replace "`r`n", "`n" } else { '' }
  $edits = if ($tool -eq 'MultiEdit') { @($ti.edits) } else { @($ti) }
  foreach ($ed in $edits) {
    $os = [string]$ed.old_string -replace "`r`n", "`n"; $ns = [string]$ed.new_string -replace "`r`n", "`n"
    if (-not $os) { $cur = $ns; continue }
    $ix = $cur.IndexOf($os, [StringComparison]::Ordinal); if ($ix -lt 0) { throw '找不到要取代的字串' }
    if ($ed.replace_all) { $cur = $cur.Replace($os, $ns) } else { $cur = $cur.Substring(0, $ix) + $ns + $cur.Substring($ix + $os.Length) }
  }
  return $cur
}
# ---- 讀懂指令 ----
# 把指令拆成個別指令再判斷：引號、heredoc、註解裡的文字不是指令，$( ) 與反引號裡的是。只求看懂常見寫法，
# 其餘記在 odd：不影響這裡的判斷，但 Test-Shell 不會因此放寬
$TokenBash = [regex]'\G(?:(?<ws>[ \t]+|\\\r?\n)|(?<here><<-?(?!<))|(?<sub>\$\(|[<>]\()|(?<rd>(?:\d+|&)?(?:>>|>\||>&|<<<|<>|<&|<|>))|(?<sep>\r?\n|\r|&&|\|\||\|&|;;|[;|&()])|(?<sq>''[^'']*(?:''|$))|(?<dq>")|(?<bt>`)|(?<esc>\\[\s\S])|(?<cm>#)|(?<ch>[^\s''"\\;&|()<>`$#]+|[\s\S]))'
$TokenPs = [regex]'\G(?:(?<ws>[ \t]+|`\r?\n)|(?<cm><#[\s\S]*?(?:#>|$)|#)|(?<hs>@''[ \t]*\r?\n[\s\S]*?(?:\n''@|$))|(?<hd>@"[ \t]*\r?\n)|(?<sub>[$@]\()|(?<rd>(?:\d|\*)?(?:>>|>&\d|>|<))|(?<sep>\r?\n|\r|&&|\|\||[;|&(){}])|(?<sq>''(?:[^'']|'''')*(?:''|$))|(?<dq>")|(?<esc>`[\s\S])|(?<ch>[^\s''"`;&|(){}<>$@#]+|[\s\S]))'
function Read-Commands([string]$cmd, [bool]$ps) {
  $st = @{ s = $cmd; i = 0; ps = $ps; re = $(if ($ps) { $TokenPs } else { $TokenBash }); segs = [Collections.Generic.List[object]]::new(); here = [Collections.Generic.List[object]]::new(); scope = 0; block = $false; odd = $false; idle = [Collections.Generic.List[object]]::new() }
  while ($st.i -lt $cmd.Length) { Read-List $st '' }
  return ,$st
}
function New-Segment([int]$scope, [string]$before) { @{ words = [Collections.Generic.List[string]]::new(); writes = [Collections.Generic.List[string]]::new(); bodies = [Collections.Generic.List[string]]::new(); reads = [Collections.Generic.List[string]]::new(); plain = [Collections.Generic.List[string]]::new(); scope = $scope; before = $before; after = ''; first = $false } }
function Read-List($st, [string]$close) {
  # 讀到 $close 為止；每個 ( )、$( ) 各是一個範圍，裡面換目錄不影響外面
  $st.scope++; $scope = $st.scope; $first = $true; $seg = New-Segment $scope ''
  $word = [Text.StringBuilder]::new(); $bare = [Text.StringBuilder]::new(); $open = $false; $rd = ''; $q = [char]34; $from = 0   # $bare：引號裡有空白的部分換成 TEXT
  while ($true) {
    $m = if ($st.i -lt $st.s.Length) { $st.re.Match($st.s, $st.i) } else { $null }
    $sep = if ($m -and $m.Groups['sep'].Success) { $m.Value } else { $null }
    if ($open -and (-not $m -or $null -ne $sep -or $m.Groups['ws'].Success -or $m.Groups['rd'].Success -or $m.Groups['here'].Success)) {
      $w = $word.ToString(); $null = $word.Clear(); $b = $bare.ToString(); $null = $bare.Clear(); $open = $false
      if ($w -eq '--%') { $st.odd = $true }
      if ($rd) {
        $copy = $rd.EndsWith('&') -and $w -match '^(\d+-?|-)$'
        if ($rd -eq '<') { $seg.reads.Add($w) } elseif ($rd.Contains('>') -and -not $copy) { $seg.writes.Add($w) }
        if ($rd.Contains('>') -and ($copy -or $w -cin '/dev/null','$null')) { $st.idle.Add(@($from, ($st.i - $from))) }   # 沒有寫入任何檔案
        $rd = ''
      } else { $seg.words.Add($w); $seg.plain.Add($b) }
    }
    if ($rd -and (-not $m -or $null -ne $sep)) { $st.odd = $true }
    if (-not $m -or $null -ne $sep) {
      if ($seg.words.Count -or $seg.writes.Count -or $seg.reads.Count) { $seg.after = "$sep" -replace '[\r\n]+', "`n"; $seg.first = $first; $first = $false; $st.segs.Add($seg) }
      $rd = ''
    }
    if (-not $m) { if ($close) { $st.odd = $true }; return }
    $at = $st.i; $st.i += $m.Length
    if ($null -ne $sep) {
      if ($sep -match '[\r\n]') { Read-HereBodies $st }
      if ($sep -in ';;','&','{','}',"`r" -or ($sep -eq ')' -and $sep -ne $close) -or ($sep -eq '(' -and $seg.words.Count)) { $st.odd = $true }
      if ($sep -eq $close) { return }
      $before = $sep -replace '[\r\n]+', "`n"
      if ($sep -eq '(') { Read-List $st ')' } elseif ($sep -eq '{') { $st.block = $true; Read-List $st '}' }
      $seg = New-Segment $scope $before
    }
    elseif ($m.Groups['ws'].Success) { if ($m.Value.Contains("`n")) { $st.odd = $true } }
    elseif ($m.Groups['cm'].Success) {
      if ($m.Value -ne '#') { $st.odd = $true }
      if ($open -and $m.Value -eq '#') { $null = $word.Append('#'); $null = $bare.Append('#') }
      elseif ($m.Value -eq '#') { $n = $st.s.IndexOfAny([char[]]"`r`n", $st.i); $st.i = $(if ($n -lt 0) { $st.s.Length } else { $n }) }
    }
    elseif ($m.Groups['here'].Success) {
      $d = ([regex]'\G[ \t]*(?:''([^'']*)''|"([^"]*)"|(\\?[^\s''";&|()<>]+))').Match($st.s, $st.i)
      if ($d.Success) { $st.i += $d.Length; $name = $d.Groups[1].Value + $d.Groups[2].Value + $d.Groups[3].Value.TrimStart('\')
        $st.here.Add(@{ name = $name; tabs = $m.Value.EndsWith('-'); plain = -not $d.Groups[3].Success -or $d.Groups[3].Value.StartsWith('\'); seg = $seg }) } else { $st.odd = $true }
    }
    elseif ($m.Groups['rd'].Success) { $rd = $m.Value; $from = $at; if ($rd -match '&\d$') { $rd = ''; $st.idle.Add(@($at, $m.Length)) } elseif ($rd -in '<<<','<>','<&' -or ($st.ps -and $rd -eq '<')) { $st.odd = $true } }
    else {
      $quoted = $false
      if ($m.Groups['sq'].Success) {
        $x = $m.Value; $quoted = $true; if ($x.Length -lt 2 -or -not $x.EndsWith("'")) { $st.odd = $true }
        $x = $x.Trim("'"); if ($st.ps) { $x = $x -replace "''", "'" }
      }
      elseif ($m.Groups['hs'].Success) { $x = $m.Value; $quoted = $true; if (-not $x.EndsWith("'@")) { $st.odd = $true } }
      elseif ($m.Groups['dq'].Success) { $x = Read-Quoted $st '"'; $quoted = $true }
      elseif ($m.Groups['hd'].Success) { $x = Read-Quoted $st "`n$q@"; $quoted = $true; $st.odd = $true }
      elseif ($m.Groups['sub'].Success) { if ($m.Value -match '^[<>]') { $st.odd = $true }; Read-List $st ')'; $x = '$()' }
      elseif ($m.Groups['bt'].Success) { $x = Read-Backtick $st; $st.odd = $true }
      elseif ($m.Groups['esc'].Success) { $x = $m.Value.Substring(1); $st.odd = $true }
      else { $x = $m.Value; if ($x -match '[^\x21-\x7e]|[{}\[\]*?~!^%]' -or ($x -eq '$' -and ([regex]'\G\w').Match($st.s, $st.i).Length -eq 0)) { $st.odd = $true } }
      if ($quoted -and $st.ps -and $x -match '[\u2018-\u201f]') { $st.odd = $true }   # PowerShell 也把這些當成引號
      $null = $word.Append($x); $null = $bare.Append($(if ($quoted -and $x -match '\s') { 'TEXT' } else { $x })); $open = $true
    }
  }
}
function Read-Backtick($st) {   # bash 的 `指令`
  $m = ([regex]'\G((?:[^`\\]|\\[\s\S])*)`?').Match($st.s, $st.i); $st.i += $m.Length
  Add-Nested $st ($m.Groups[1].Value -replace '\\([`$\\])', '$1')
  return '$()'
}
function Add-Nested($st, [string]$text) {
  $in = Read-Commands $text $st.ps
  foreach ($x in $in.segs) { $x.scope += $st.scope; $st.segs.Add($x) }
  $st.scope += $in.scope; $st.odd = $true; if ($in.block) { $st.block = $true }
}
function Read-Quoted($st, [string]$end) {   # 雙引號內：文字照抄，$( ) 與 bash 的反引號仍是指令；$end 空白＝讀到最後
  $out = [Text.StringBuilder]::new(); $esc = if ($st.ps) { '`' } else { '\' }
  $re = if ($st.ps) { [regex]'\G[^"`$\n]+' } else { [regex]'\G[^"\\`$\n]+' }
  while ($st.i -lt $st.s.Length) {
    $m = $re.Match($st.s, $st.i); if ($m.Success) { $null = $out.Append($m.Value); $st.i += $m.Length; continue }
    if ($end -and [string]::CompareOrdinal($st.s, $st.i, $end, 0, $end.Length) -eq 0) {
      $st.i += $end.Length
      if ($st.ps -and $end -eq '"' -and $st.i -lt $st.s.Length -and $st.s[$st.i] -eq '"') { $null = $out.Append('"'); $st.i++; continue }
      $end = ''; break
    }
    $c = [string]$st.s[$st.i]; $st.i++
    if ($c -eq $esc -and $st.i -lt $st.s.Length) { $n = [string]$st.s[$st.i]; $st.i++; if ($n -eq "`n" -and -not $st.ps) { continue }; $null = $out.Append($(if ($st.ps -or '"\$`'.Contains($n)) { $n } else { "$c$n" })) }
    elseif ($c -eq '$' -and $st.i -lt $st.s.Length -and $st.s[$st.i] -eq '(') { $st.i++; Read-List $st ')'; $null = $out.Append('$()') }
    elseif ($c -eq '`') { $null = $out.Append((Read-Backtick $st)) }
    else { $null = $out.Append($c) }
  }
  if ($end) { $st.odd = $true }   # 沒有結尾
  return $out.ToString()
}
function Read-HereBodies($st) {
  foreach ($h in @($st.here)) {
    $lead = if ($h.tabs) { '\t*' } else { '' }
    $m = ([regex]("(?m)^$lead" + [regex]::Escape($h.name) + '\r?$')).Match($st.s, $st.i)
    $stop = if ($m.Success) { $m.Index } else { $st.s.Length }
    $body = $st.s.Substring($st.i, $stop - $st.i); $st.i = $stop + $m.Length
    $h.seg.bodies.Add($body); if (-not $m.Success -or (-not $h.plain -and $body -match '[$`\\]')) { $st.odd = $true }
    if (-not $h.plain) { $in = @{ s = $body; i = 0; ps = $false; re = $TokenBash; segs = $st.segs; here = [Collections.Generic.List[object]]::new(); scope = $st.scope; block = $false; odd = $false; idle = [Collections.Generic.List[object]]::new() }; $null = Read-Quoted $in ''; $st.scope = $in.scope }
  }
  $st.here.Clear()
}

# ---- 路徑 ----
$OnWindows = $IsWindows -ne $false
function Resolve-Full([string]$p, [string]$dir) {   # 同一個檔案的各種寫法都變成同一個絕對路徑；看不懂就丟例外
  if ($OnWindows) {
    $p = $p -replace '^[\\/]{2}[?.][\\/]', ''
    if (-not $script:Ps) { $p = $p -replace '^/([A-Za-z])(?=/|$)', '$1:/' -replace '^/tmp(?=/|$)', ([IO.Path]::GetTempPath().TrimEnd('\') -replace '\$', '$$$$') }   # 只有 bash 這樣解讀
    if ($p -match '^[A-Za-z]:$') { $p += '\' }
    $p = $p -replace '(?<!^[A-Za-z]):.*$', '' -replace '(?<=[^\\/. ])[. ]+(?=[\\/]|$)', ''
  }
  if (-not [IO.Path]::IsPathRooted($p)) { $p = Join-Path $dir $p }
  $full = [IO.Path]::GetFullPath($p); if ($full.Length -gt 3) { $full = $full.TrimEnd('\', '/') }
  return $full   # Windows 上 GetFullPath 也會展開 8.3 短檔名
}
function Get-Name([string]$p) { try { return (Resolve-Full $p $script:Cwd) -replace '\\', '/' } catch { return $p -replace '\\', '/' } }
function Test-Inside([string]$p, [string]$folder) { $c = if ($OnWindows) { 'OrdinalIgnoreCase' } else { 'Ordinal' }; return ($p + [IO.Path]::DirectorySeparatorChar).StartsWith($folder.TrimEnd('\', '/') + [IO.Path]::DirectorySeparatorChar, [StringComparison]$c) }
function Test-Literal([string]$p) { return $p -and $p -notmatch '[$*?`%{}\[\],\x00-\x1f]|^~|^-$' }
# 登記過的 git 工作目錄。查不到就回傳 $null，由呼叫者當成不確定
$WorktreeMs = 3000
function Get-Worktrees {
  if ($null -eq $script:Trees) {
    $script:Trees = @{ list = $null }
    try {
      $i = [Diagnostics.ProcessStartInfo]::new('git', 'worktree list --porcelain')
      $i.WorkingDirectory = $Root; $i.UseShellExecute = $false; $i.CreateNoWindow = $true
      $i.RedirectStandardOutput = $true; $i.StandardOutputEncoding = [Text.Encoding]::UTF8
      $p = [Diagnostics.Process]::Start($i); $text = $p.StandardOutput.ReadToEndAsync()
      if (-not $p.WaitForExit($WorktreeMs)) { try { $p.Kill() } catch {} }
      elseif ($p.ExitCode -eq 0 -and $text.Wait($WorktreeMs)) {
        $list = @(foreach ($l in $text.Result -split "`r?`n") { if ($l.StartsWith('worktree ')) { Resolve-Full $l.Substring(9) $Root } })
        if ($list.Count) { $script:Trees.list = $list }
      }
    } catch {}
  }
  return $script:Trees.list
}
function Test-Temporary([string]$p, [string]$dir) {
  # 只有確定在暫存區裡面的路徑才算；專案本身、git 工作目錄（本身、裡面、包含它的）、經過連結的路徑都不算
  if (-not (Test-Literal $p)) { return $false }
  if ($OnWindows -and $p -match '^[\\/]' -and ($script:Ps -or $p -notmatch '^/([A-Za-z]|tmp)/|^\\\\\?\\')) { return $false }
  if ($p -match '^[A-Za-z]:(?![\\/])') { return $false }
  if (-not $dir -and $p -notmatch '^([\\/]|[A-Za-z]:[\\/])') { return $false }
  try {
    $full = Resolve-Full $p $(if ($dir) { $dir } else { $Root }); $temp = Resolve-Full ([IO.Path]::GetTempPath()) $Root; $own = Resolve-Full $Root $Root
    if (-not (Test-Inside $full $temp) -or (Test-Inside $temp $full) -or (Test-Inside $full $own) -or (Test-Inside $own $full)) { return $false }
    for ($x = $full; $x; $x = Split-Path $x -Parent) { if (Test-Path -LiteralPath (Join-Path $x '.git')) { return $false } }
    $trees = Get-Worktrees; if (-not $trees) { return $false }
    foreach ($t in $trees) { if ((Test-Inside $full $t) -or (Test-Inside $t $full)) { return $false } }
    for ($x = $full; (Test-Inside $x $temp) -and -not (Test-Inside $temp $x); $x = Split-Path $x -Parent) {
      if (([IO.Directory]::Exists($x) -or [IO.File]::Exists($x)) -and ([IO.File]::GetAttributes($x) -band [IO.FileAttributes]::ReparsePoint)) { return $false }
    }
    return $true
  } catch { return $false }
}
$Protected = '\.feature$|(^|/)\.ai-hooks(/|$)|(^|/)\.cursor/hooks\.json$|(^|/)\.claude/settings(\.local)?\.json$|(^|/)\.github/workflows(/|$)|(^|/)\.githooks(/|$)'
function Test-ProtectedPath([string]$p) { $Cfg.protectSpecs -and -not $Privileged -and $p -and (Get-Name $p) -match $Protected }

# ---- 判斷指令 ----
function Get-CurrentBranch([string]$dir) {
  $ErrorActionPreference = 'Continue'
  try { $b = (& git -C $dir symbolic-ref --short -q HEAD 2>$null); if ($LASTEXITCODE -eq 0) { return [string]$b } } catch {}
  return ''
}
function Test-PushSettings([string]$dir) {   # 有設定會改變推送的目的地
  $ErrorActionPreference = 'Continue'
  try { $set = @(& git -C $dir config --get-regexp '^(push\.default|remote\..*\.(push|mirror))$' 2>$null) } catch { return $true }
  return [bool]@($set | Where-Object { $_ -notmatch '^push\.default (simple|current|nothing|matching)$' }).Count
}
$ToMain = @('deny', '不可直接推送到 main，請推到自己的分支再開 PR'); $Forced = @('deny', '強制推送會覆寫遠端歷史')
$Unclear = @('ask', 'git push，看不出推送到哪個分支（請寫明遠端與分支）'); $NoVerify = @('deny', '以 --no-verify 或其他設定跳過 git hooks')
$NotYours = @('deny', '開發代理不可修改 BDD 情境（.feature）、hook 設定或 CI 流程'); $Deletes = @('ask', '遞迴刪除'); $Secret = @('deny', '讀取機密檔（.env/金鑰）')
function Test-Push([string[]]$w, [string]$at, [bool]$known, [bool]$clear) {
  $names = @(); $repoGiven = $false; $everything = $false; $tags = $false; $options = $true
  for ($i = 0; $i -lt $w.Count; $i++) {
    $x = $w[$i]
    if ($options -and $x -eq '--') { $options = $false; continue }
    if (-not $options -or -not $x.StartsWith('-') -or $x -eq '-') { $names += $x; continue }
    if ($x -match '^--forc' -or $x -cmatch '^-[a-np-zA-Z0-9]*f') { return $Forced }
    if ($x -match '^--no-ver') { return $NoVerify }
    if ($x -match '^--(mi|al|br)') { $everything = $true }
    elseif ($x -eq '--tags') { $tags = $true; $clear = $false }
    elseif ($x -in '-o','--push-option','--receive-pack','--exec','--repo') { $i++; if ($x -eq '--repo') { $repoGiven = $true } }
    elseif ($x -like '--repo=*') { $repoGiven = $true }
    elseif ($x -cnotin '-n','-u','--set-upstream','-v','--verbose','-q','--quiet','--progress','--no-progress','--porcelain','--dry-run','--atomic','--no-atomic','--thin','--no-thin','--verify','--signed','--no-signed','--ipv4','--ipv6','-4','-6','--no-follow-tags' -and $x -notlike '--push-option=*' -and $x -notlike '-o?*') { $clear = $false }
  }
  # 第一個名稱是遠端，其餘是要推送的分支
  $refs = @(if ($repoGiven) { $names } else { $names | Select-Object -Skip 1 })
  if ($refs | Where-Object { $_.StartsWith('+') }) { return $Forced }
  if ($everything) { return $ToMain }
  if (-not $refs.Count -and $tags) { return $Unclear }   # 只推送標籤
  if (-not $refs.Count) { $refs = @('HEAD'); $clear = $false }   # 目的地由設定決定
  foreach ($ref in $refs) {
    if ($ref -eq ':') { return $ToMain }
    if ($ref.StartsWith(':')) { $clear = $false }   # 刪除分支
    $to = if ($ref.Contains(':')) { $ref.Substring($ref.IndexOf(':') + 1) } else { $ref }
    if ($to -in 'HEAD','@') { $to = if ($known) { Get-CurrentBranch $at } else { '' } }
    $to = $to -replace '^(refs/)?heads/', ''
    if ($to -and 'main' -like ($to -replace '[\[\]?]', '`$0')) { return $ToMain }
    if ($to -match '^refs/\*') { return $ToMain }
    if ($to -notmatch '^[A-Za-z_][\w./-]*$' -or $to -match '^(refs/|v\d|tag$)') { $clear = $false }   # 變數、萬用字元、標籤、不明
  }
  if (-not $clear -or (Test-PushSettings $at)) { return $Unclear }
  return $null
}
function Test-Git([string[]]$w, [string]$dir, [bool]$known) {
  $at = $dir; $clear = $true
  for ($i = 0; $i -lt $w.Count -and $w[$i].StartsWith('-'); $i++) {
    if ($w[$i] -ceq '-C') { $i++; if ($i -lt $w.Count -and (Test-Literal $w[$i])) { try { if ($w[$i] -match '^([\\/]|[A-Za-z]:)') { $known = $true }; $at = Resolve-Full $w[$i] $at } catch { $known = $false } } else { $known = $false } }
    elseif ($w[$i] -cin '-c','--config-env') { $i++; if ($i -ge $w.Count) { break }; if ($w[$i] -match '^core\.hookspath') { return $NoVerify }; if ($w[$i] -match '^alias\.') { return $Unclear }; if ($w[$i] -match '^(push|remote|branch|url|include)') { $clear = $false } }
    elseif ($w[$i] -match '^--config-env=core\.hookspath') { return $NoVerify }
    elseif ($w[$i] -match '^--(git-dir|work-tree|namespace)') { $known = $false; if ($w[$i] -notlike '*=*') { $i++ } }
  }
  if ($i -ge $w.Count) { return $null }
  $sub = $w[$i]; $rest = [string[]]@($w | Select-Object -Skip ($i + 1))
  if ($sub -ceq 'push') { return Test-Push $rest $at $known $clear }
  if ($sub -cin 'commit','merge','am','rebase','cherry-pick','revert','pull') {
    for ($k = 0; $k -lt $rest.Count -and $rest[$k] -ne '--'; $k++) {
      if ($rest[$k] -cin '-m','-F','-C','-c','-t','--message','--file','--author','--date','--template','--trailer','-X') { $k++; continue }
      if ($rest[$k] -match '^--no-ver' -or ($sub -ceq 'commit' -and $rest[$k] -cmatch '^-[abeiopqsvz]*n')) { return $NoVerify }
    }
    if ($sub -cne 'rebase') { return $null }
  }
  if ($sub -ceq 'config' -and ($rest -match '^core\.hookspath$') -and -not ($rest -match '^(--get.*|get|-l|--list)$')) { return $NotYours }
  if ($sub -cin 'checkout','restore','apply','rm','mv') {
    foreach ($x in $rest) { $x = $x -replace '^--?[\w-]+=', ''; if (-not $x.StartsWith('-')) { $old = $script:Cwd; $script:Cwd = $at; $hit = Test-ProtectedPath $x; $script:Cwd = $old; if ($hit) { return $NotYours } } }
  }
  $line = "git $sub " + ($rest -join ' ')
  if ($sub -cin 'reset','clean','checkout','restore') { return Test-Rules $line }
  if ($sub -cin 'rebase','submodule','bisect','filter-branch') { return Test-Unknown $line }
  return $null
}
function Test-Rules([string]$line) {
  foreach ($r in $Deny) { if ($line -match $r[0]) { return @('deny', $r[1]) } }
  foreach ($r in $Ask) { if ($line -match $r[0]) { return @('ask', $r[1]) } }
  return $null
}
function Test-Unknown([string]$line) {   # 看不懂的程式：文字裡有 git push 之類就不放行
  if ($line -match '\bgit\b[^\r\n]*--no-verify') { return $NoVerify }
  $slash = $line -replace '\\', '/'
  if (-not $Privileged -and $Cfg.protectSpecs -and $slash -match '\.feature\b|\.ai-hooks/|\.cursor/hooks\.json|\.claude/settings|\.github/workflows|\.githooks|core\.hooksPath' -and $line -match '\b(Set-Content|Add-Content|Out-File|Remove-Item|Move-Item|Copy-Item|rm|mv|cp|del|tee|truncate|sed\s+-i|git\s+config)\b') { return $NotYours }
  $d = Test-Rules $line; if ($d) { return $d }
  if ($line -match '\bgit(\.exe)?["'']?\s+(-\S+\s+(\S+\s+)?)*push\b') { return $Unclear }
  return $null
}
$Writers = 'Set-Content|Add-Content|Clear-Content|Out-File|New-Item|Remove-Item|Move-Item|Copy-Item|Rename-Item|Tee-Object|rm|rmdir|mv|move|cp|copy|del|erase|ren|tee|truncate|touch|install|ln|dd|patch|unlink|ni|ri|mi|cpi|rni|ac|sc|clc'
$Readers = 'cat','type','more','less','head','tail','Get-Content','gc','bat','grep','egrep','rg','ls','dir','wc','diff','stat','file','echo','printf','Write-Output','Write-Host','Select-String','Get-ChildItem','gci','Test-Path','Get-Item','Get-FileHash','sha256sum','md5sum','cd','pushd','gh','sort','uniq','cut','tr','jq','true','false','test','[','export','set'
$Shells = 'bash','sh','zsh','dash','pwsh','powershell','cmd','eval','iex','Invoke-Expression','xargs','source','ssh'
function Test-Delete([string[]]$w, [string]$dir) {   # rm -r、Remove-Item -Recurse
  $recursive = $false; $targets = @(); $options = $true
  for ($i = 1; $i -lt $w.Count; $i++) {
    $x = $w[$i]
    if ($options -and $x -eq '--') { $options = $false; continue }
    if (-not $options -or -not $x.StartsWith('-')) { $targets += $x; continue }
    if ($x -match '^(--recursive|-[a-z]*r[a-z]*(:\$true)?)$' -and $x -notmatch '^-(ErrorAction|Force|Verbose|LiteralPath|WarningAction|Credential|Filter|Confirm.*)$') { $recursive = $true }
    elseif ($x -in '-ErrorAction','-EA') { $i++ }
    elseif ($x -notmatch '^(-[fvdiI]+|--force|--verbose|-Path|-LiteralPath|-Force|-Verbose|-Confirm:\$false|-fo)$') { $targets += '$' }   # 不認得的選項
  }
  if (-not $recursive) { return $null }
  if (-not $targets.Count) { return $Deletes }
  foreach ($t in $targets) { if (-not (Test-Temporary $t $dir)) { return $Deletes } }
  return $null
}
function Skip-Prefix($words) {   # 前面可以有變數設定、sudo、if 之類的字
  $w = [string[]]@($words); $i = 0; $wrapped = $false
  while ($i -lt $w.Count) {
    if ($w[$i] -match '^([A-Za-z_]\w*\+?=.*|if|while|until|then|do|else|elif|!|\{|\.|command|exec|nohup|time)$') { $i++ }
    elseif ($w[$i] -match '^\$[\w:.]+$' -and $i + 1 -lt $w.Count -and $w[$i + 1] -match '^[-+*/]?=$') { $i += 2 }
    elseif ($w[$i] -in 'sudo','env','timeout','nice','stdbuf') { $wrapped = $true; $i++ }
    elseif ($wrapped -and $w[$i] -match '^(-.*|\d+[smh]?)$') { $i++ }
    else { break }
  }
  return $w | Select-Object -Skip $i
}
function Test-Segment($seg, $next, [string]$dir, [bool]$ps, [int]$depth) {
  foreach ($f in $seg.reads) { if (Test-SecretPath $f) { return $Secret } }
  foreach ($f in $seg.writes) { if ($f -notin '/dev/null','$null','NUL' -and (Test-ProtectedPath $f)) { return $NotYours } }
  $w = [string[]]@(Skip-Prefix $seg.words); if (-not $w.Count) { return $null }
  $exe = ($w[0] -split '[\\/]')[-1] -replace '\.(exe|cmd|bat)$', ''; $line = (@($exe) + @($w | Select-Object -Skip 1)) -join ' '
  $rest = [string[]]@($w | Select-Object -Skip 1)
  if ($exe -eq 'git') { return Test-Git $rest $dir ([bool]$dir) }
  if ($exe -in $Shells -and $depth -lt 4) {
    $isPs = $exe -in 'pwsh','powershell','iex','Invoke-Expression'; $text = $null
    if ($exe -in 'eval','iex','Invoke-Expression') { $text = $rest -join ' ' }
    elseif ($exe -eq 'cmd') {   # /c 之後整段是另一個指令，它自己的開關要留著
      for ($k = 0; $k -lt $rest.Count; $k++) { if ($rest[$k] -match '^/[ckr](.*)$') { $text = (@($Matches[1]) + @($rest | Select-Object -Skip ($k + 1)) -join ' ').Trim(); break } }
    }
    elseif ($exe -ne 'xargs') { for ($k = 0; $k -lt $rest.Count; $k++) { if ($rest[$k] -match $(if ($isPs) { '^-c(ommand)?$' } else { '^-[a-z]*c$' })) { $text = ($rest | Select-Object -Skip ($k + 1) -First $(if ($isPs) { 999 } else { 1 })) -join ' '; break } } }
    foreach ($t in @($text) + @($seg.bodies)) { if ($t) { $d = Test-Commands $t $dir $isPs ($depth + 1); if ($d) { return $d } } }
    if ($text) { return $null }
    return Test-Unknown $line
  }
  if ($next -and $seg.after -match '^\|&?$' -and $next.words.Count) {   # 輸出交給 shell 執行
    $to = @(Skip-Prefix $next.words); $to = ("$($to[0])" -split '[\\/]')[-1] -replace '\.exe$', ''
    if ($to -in $Shells -or $to -in 'Remove-Item','ri','Move-Item','mi') { $d = Test-Unknown ("$line | $($next.words -join ' ') " + ($seg.bodies -join "`n")); if ($d) { return $d } }
  }
  if ($exe -in 'rd','rmdir' -and $rest -match '^/s$') { $d = Test-Rules $line; return $(if ($d) { $d } else { $Deletes }) }
  if ($exe -match "^($Writers)$" -or ($exe -in 'sed','perl' -and $rest -match '^(-[a-z]*i|--in-place)')) {
    $paths = @($rest | ForEach-Object { $_ -replace '^--?[\w-]+[=:]', '' })
    if ($exe -in 'cp','copy','Copy-Item','cpi' -and $rest.Count -gt 1 -and -not ($rest -match '^(-t|--target-directory.*|-Destination)$')) { $paths = @($paths[-1]) }   # 只有目的地會被改
    foreach ($x in $paths) { if (-not $x.StartsWith('-') -and (Test-ProtectedPath $x)) { return $NotYours } }
    foreach ($r in $Deny) { if ($line -match $r[0]) { return @('deny', $r[1]) } }
    if ($exe -in 'rm','rmdir','Remove-Item','ri','del','erase') { return Test-Delete $w $dir }
    return $null
  }
  if ($exe -match '^(cat|type|more|less|head|tail|Get-Content|gc|bat)$') { foreach ($x in $rest) { if (Test-SecretPath $x) { return $Secret } } }
  if ($exe -in $Readers) { foreach ($r in $Deny) { if ($exe -match '^(cat|type|more|less|head|tail|Get-Content|gc|bat)$' -and $line -match $r[0]) { return @('deny', $r[1]) } }; return $null }
  if (-not $rest.Count -and $w[0] -match '\s') { return $null }   # 只是一段文字
  return Test-Unknown ($line + ' ' + ($seg.bodies -join "`n"))
}
function Test-Commands([string]$cmd, [string]$dir, [bool]$ps, [int]$depth) {
  # 逐一判斷；deny 優先於 ask，都沒有就回傳 $null
  $st = Read-Commands $cmd $ps; if (-not $depth) { $script:Parsed = $st }; $worst = $null; $moved = $false; $at = @{}; $only = @{}
  $isCd = { param($s) $s.words.Count -and $s.words[0] -in 'cd','pushd','popd','chdir','Set-Location','Push-Location','Pop-Location','sl' }
  # PowerShell 的 { } 裡換目錄會影響外面：看不出順序，就當成不知道在哪裡
  if ($st.block -and @($st.segs | Where-Object { & $isCd $_ }).Count) { $dir = ''; $moved = $true }
  for ($n = 0; $n -lt $st.segs.Count; $n++) {
    $seg = $st.segs[$n]; $s = $seg.scope; $script:Ps = $ps
    if (-not $at.ContainsKey($s)) { $at[$s] = $(if ($moved) { '' } else { $dir }) }
    if ($only[$s] -and $seg.before -ne '&&') { $at[$s] = '' }   # cd 不一定有執行
    if (& $isCd $seg) {
      $moved = $true; $to = @($seg.words | Select-Object -Skip 1 | Where-Object { $_ -notin '-LiteralPath','-Path','--' }); $new = ''
      if ($to.Count -eq 1 -and $seg.words[0] -notin 'popd','Pop-Location' -and (Test-Literal $to[0]) -and ($at[$s] -or $to[0] -match '^([\\/]|[A-Za-z]:[\\/])')) {
        try { $new = Resolve-Full $to[0] $(if ($at[$s]) { $at[$s] } else { $Root }); if (-not [IO.Directory]::Exists($new)) { $new = '' } } catch { $new = '' }
      }
      $sure = $seg.first -and $seg.after -in '&&',';',"`n",'',')'
      if (-not $sure) { if ($seg.after -eq '&&' -and $seg.before -in '&&',';',"`n") { $only[$s] = $true } else { $new = '' } }
      $at[$s] = $new; continue
    }
    $script:Cwd = if ($at[$s]) { $at[$s] } else { $Root }
    $next = if ($n + 1 -lt $st.segs.Count) { $st.segs[$n + 1] } else { $null }
    $d = Test-Segment $seg $next $at[$s] $ps $depth
    if ($d -and $d[0] -eq 'deny') { return $d }
    if ($d -and -not $worst) { $worst = $d }
  }
  return $worst
}

# ---- 不比原本的規則寬鬆 ----
# 原本的規則只比對整段文字，誤擋很多，但不會漏看。只有下列情況可以比它寬鬆，其他一律取兩者較嚴的結果：
#   1. 整段都看懂，而且每個指令都在 Test-Known 裡：引號、heredoc、註解裡的文字不算指令，別的指令的選項不算；
#      推送、遞迴刪除、略過 git hooks、改寫受保護檔照上面的判斷
#   2. 看懂寫法但有不認得的程式：只有「不寫入檔案的轉向」（2>&1、>/dev/null）不算寫入
$Before = @(
  @('deny', 'push',   '\bgit\s+push\b.*(\s--force(?!-with-lease)\b|\s-f\b)', $Forced[1]),
  @('deny', 'delete', $Deny[0][0], $Deny[0][1]),
  @('deny', '',       '\bgit\s+reset\s+--hard\b', $Deny[1][1])
) + @($Deny | Select-Object -Skip 2 | ForEach-Object { ,@('deny', '', $_[0], $_[1]) }) + @(
  @('ask', 'push',   '\bgit\s+push\b', 'git push（推送到遠端）'),
  @('ask', '',       $Ask[0][0], $Ask[0][1]), @('ask', '', $Ask[1][0], $Ask[1][1]),
  @('ask', 'delete', $Ask[2][0], $Ask[2][1]),
  @('ask', '',       $Ask[3][0], $Ask[3][1]), @('ask', '', $Ask[4][0], $Ask[4][1])
)
function Test-Before([string]$cmd, [bool]$known) {   # $known：上面已經逐一判斷過的項目不再比對
  if (-not $known) {
    if ($cmd -match '\bgit\b.*\s(--no-verify|-n)\b' -and $cmd -match '\bgit\s+(commit|push)\b') { return $NoVerify }
    if (-not $Privileged -and $Cfg.protectSpecs -and ($cmd -replace '\\', '/') -match '(\.feature\b|\.ai-hooks/|\.cursor/hooks\.json|\.claude/settings|\.github/workflows|\.githooks|core\.hooksPath)' -and $cmd -match '(>|\b(Set-Content|Add-Content|Out-File|Remove-Item|Move-Item|Copy-Item|rm|mv|cp|del|sed\s+-i|tee|truncate|git\s+config)\b)') { return $NotYours }
  }
  foreach ($r in $Before) { if (-not ($known -and $r[1]) -and $cmd -match $r[2]) { return @($r[0], $r[3]) } }
  return $null
}
$TextOnly = 'cat','type','head','tail','Get-Content','gc','grep','egrep','rg','sort','ls','dir','wc','diff','stat','file','echo','printf','Write-Output','Write-Host','Select-String','Get-ChildItem','gci','Test-Path','Get-Item','Get-FileHash','sha256sum','md5sum','cd','pushd','uniq','cut','tr','jq','true','false','test',
  'Set-Content','Add-Content','Clear-Content','Out-File','New-Item','Remove-Item','Move-Item','Copy-Item','Rename-Item','Tee-Object','rm','rmdir','mv','cp','tee','truncate','touch','mkdir'
function Test-Known($seg, [bool]$alone) {   # 認得的程式：參數裡的文字不會被當成指令執行
  $w = $seg.words; if (-not $w.Count) { return $true }
  if ($alone -and $w.Count -eq 3 -and $w[0] -match '^\$\w+$' -and $w[1] -eq '=') { return $true }   # $x = '文字'，後面沒有別的指令
  $exe = $w[0] -replace '\.exe$', ''; $rest = [string[]]@($w | Select-Object -Skip 1)
  if ($rest -match '^--?(pre|compress|host|upload|receive|exec|ext|textconv|open|no-index)|^-O|::') { return $false }
  if ($exe -cin $TextOnly) { return $true }
  if ($exe -ceq 'gh') { return $rest.Count -gt 1 -and $rest[0] -cin 'pr','issue','run' -and $rest[1] -cin 'create','edit','comment','view','list','checks','diff','status','ready' }
  if ($exe -cne 'git') { return $false }
  $i = 0; while ($i + 1 -lt $rest.Count -and $rest[$i] -ceq '-C' -and (Test-Literal $rest[$i + 1])) { $i += 2 }
  return $i -lt $rest.Count -and $rest[$i] -cin 'commit','add','status','log','diff','show','push','fetch','branch','merge','switch','tag'
}
function Test-Shell([string]$cmd, [string]$dir, [bool]$ps) {
  # 關掉 blockDangerousShell 也不放行略過 git hooks 與改寫受保護檔
  $counts = { param($d) $d -and ($Cfg.blockDangerousShell -or $d[1] -in $NoVerify[1], $NotYours[1]) }
  $script:Parsed = $null
  $d = Test-Commands $cmd $(if ($dir) { $dir } else { $Root }) $ps 0
  if (-not (& $counts $d)) { $d = $null }
  if ($d -and $d[0] -eq 'deny') { return $d }
  $st = $script:Parsed; $was = @()
  if ($st.odd) { $was += ,(Test-Before $cmd $false) }
  elseif (@($st.segs | Where-Object { -not (Test-Known $_ ($st.segs.Count -eq 1)) }).Count) {
    $text = [Text.StringBuilder]::new($cmd)
    foreach ($x in $st.idle) { for ($k = $x[0]; $k -lt $x[0] + $x[1]; $k++) { $text[$k] = ' ' } }
    $was += ,(Test-Before $text.ToString() $false)
  }
  else { foreach ($seg in $st.segs) { $was += ,(Test-Before ($seg.plain -join ' ') $true) } }
  foreach ($x in $was) { if ((& $counts $x) -and (-not $d -or $x[0] -eq 'deny')) { $d = $x; if ($d[0] -eq 'deny') { return $d } } }
  if ($d) { return $d }
  return @('allow', '')
}
function Test-SecretPath([string]$p) { return ($Cfg.protectSecrets -and $p -and ((Get-Name $p) -match $SecretPath)) }

function Invoke-Bounded([string]$exe, [string[]]$argv, [int]$sec) {
  # 有逾時上限的外部程式呼叫；回傳 @(exitCode, output)
  $o = Join-Path $LogDir ("run-{0}.out" -f $PID); $e = "$o.err"
  New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
  $p = Start-Process -FilePath $exe -ArgumentList $argv -WorkingDirectory $script:WorkDir -NoNewWindow -PassThru -RedirectStandardOutput $o -RedirectStandardError $e
  if (-not $p.WaitForExit($sec * 1000)) { try { $p.Kill() } catch {}; return @(124, "逾時 ${sec}s：$exe $($argv -join ' ')") }
  $txt = ((Get-Content $o -Raw -ErrorAction SilentlyContinue) + (Get-Content $e -Raw -ErrorAction SilentlyContinue))
  Remove-Item $o, $e -ErrorAction SilentlyContinue
  if ($txt.Length -gt 3000) { $txt = '…' + $txt.Substring($txt.Length - 3000) }
  return @($p.ExitCode, $txt)
}
function Find-Up([string]$start, [string]$name) {
  $d = $start
  while ($d -and $d.Length -ge $Root.Length) { if (Test-Path (Join-Path $d $name)) { return $d }; $d = Split-Path $d -Parent }
  return $null
}
function Get-Exe([string]$n) { $c = Get-Command $n -ErrorAction SilentlyContinue | Select-Object -First 1; if ($c) { $c.Source } else { $null } }

function Invoke-EditChecks([string]$file) {
  $findings = @()
  if (-not $file -or -not (Test-Path -LiteralPath $file)) { return $findings }
  $ext = [IO.Path]::GetExtension($file).ToLower(); $name = [IO.Path]::GetFileName($file)
  $isTest = $file -match '([\\/](tests?|__tests__|benches)[\\/])|(_test\.rs$)|(\.(test|spec)\.[jt]sx?$)'
  # 1) 只格式化這一個檔案（工具不存在就略過）
  if ($Cfg.formatOnEdit) {
    if ($ext -eq '.rs' -and ($rf = Get-Exe 'rustfmt')) { $script:WorkDir = Split-Path $file; $r = Invoke-Bounded $rf @('--edition','2021',"`"$file`"") $Cfg.toolTimeoutSec; if ($r[0] -ne 0) { $findings += "rustfmt 失敗：$($r[1])" } }
    if ($ext -in '.ts','.tsx','.js','.jsx','.mjs','.cjs','.vue','.svelte') {
      $nm = Find-Up (Split-Path $file) 'node_modules'
      if ($nm) {
        $script:WorkDir = $nm; $bin = Join-Path $nm 'node_modules\.bin'
        foreach ($t in @(@('prettier', @('--write')), @('eslint', @('--fix','--max-warnings=0')))) {
          $exe = @((Join-Path $bin "$($t[0]).cmd"), (Join-Path $bin $t[0])) | Where-Object { Test-Path $_ } | Select-Object -First 1
          if ($exe) { $r = Invoke-Bounded $exe ($t[1] + "`"$file`"") $Cfg.toolTimeoutSec; if ($r[0] -ne 0) { $findings += "$($t[0]) 回報問題：$($r[1])" } }
        }
      }
    }
  }
  # 2) 明確規則檢查
  if ($Cfg.guardOnEdit -and -not $isTest) {
    $lines = @(Get-Content -LiteralPath $file -Encoding UTF8 -ErrorAction SilentlyContinue)
    $n = 0
    foreach ($l in $lines) {
      $n++
      if ($ext -eq '.rs' -and $l -match '^\s*#\[cfg\(test\)\]') { break }   # 之後是測試模組
      if ($l -match '^\s*(//|\*|/\*)') { continue }
      if ($ext -eq '.rs' -and $l -match '\.(unwrap|expect)\s*\(') { $findings += "${name}:$n 產品程式使用 unwrap()/expect()，請改用 Result/? 或明確處理" }
      if ($ext -in '.ts','.tsx','.js','.jsx' -and $l -match '\bconsole\.log\s*\(') { $findings += "${name}:$n 殘留 console.log，請改用正式 logger 或移除" }
      if ($l -match '(?i)(api[_-]?key|secret|passw(or)?d|access[_-]?token|private[_-]?key)\s*[:=]\s*["''][^"''\s]{8,}["'']|AKIA[0-9A-Z]{16}|-----BEGIN [A-Z ]*PRIVATE KEY-----|\bgh[pousr]_[A-Za-z0-9]{30,}') { $findings += "${name}:$n 疑似寫死的機密，請改由設定/環境變數/金鑰庫讀取" }
      if ($findings.Count -ge 20) { $findings += '（超過 20 筆，其餘省略）'; break }
    }
  }
  if (Test-ProtectedPath $file) { $findings += "${name}：角色 $($Cfg.role) 不可修改 BDD 情境、hook 設定或 CI 流程，請用 git 還原這個檔案" }
  if (Test-BoardPath $file) {
    $be = try { $job = Start-OldBoard $file; $text = [IO.File]::ReadAllText($file); @(Test-BoardText $text $job $text) } catch { @("無法驗證 board.json：$($_.Exception.Message)") }   # fail closed
    $findings += @($be | ForEach-Object { "board.json：$_" })
  }
  New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
  if ($findings.Count) {
    Add-Content -LiteralPath $StateFile -Value ($findings | ForEach-Object { $_ -replace "`r?`n", ' ' }) -Encoding UTF8
  }
  Add-Content -LiteralPath (Join-Path $LogDir 'edited.txt') -Value $file -Encoding UTF8 -ErrorAction SilentlyContinue
  return $findings
}

function Invoke-StopChecks {
  $msgs = @()
  $edited = Join-Path $LogDir 'edited.txt'
  if (Test-Path $StateFile) { $msgs += @(Get-Content $StateFile -Encoding UTF8 | Select-Object -Unique -First 30); Remove-Item $StateFile -Force }
  $hadEdits = Test-Path $edited
  if ($hadEdits -and $Cfg.requireBoardUpdate -and $Cfg.role -eq 'dev-agent') {
    $files = @(Get-Content $edited -Encoding UTF8 -ErrorAction SilentlyContinue)
    $bp = Join-Path $Root $Cfg.boardPath
    if ((Test-Path -LiteralPath $bp) -and -not ($files | Where-Object { [IO.Path]::GetFileName($_) -ieq 'board.json' })) {
      $msgs += "這輪改了程式但沒有更新看板：請在 $($Cfg.boardPath) 把你的 Task 卡片更新 updatedAt、追加 history（from/to/by），必要時調整燈號與原因"
    }
  }
  Remove-Item $edited -ErrorAction SilentlyContinue
  if ($Cfg.stopTests -and $hadEdits) {     # 本輪沒改檔就不跑測試
    $cmds = @($Cfg.testCommands)
    if (-not $cmds.Count) {
      foreach ($d in @($Root, (Join-Path $Root 'src-tauri'))) { if (Test-Path (Join-Path $d 'Cargo.toml')) { $cmds += ,@($d, 'cargo', 'test --quiet'); if ($Cfg.stopClippy) { $cmds += ,@($d, 'cargo', 'clippy --quiet -- -D warnings') }; break } }
      $pj = Join-Path $Root 'package.json'
      if ((Test-Path $pj) -and ((Get-Content $pj -Raw) -match '"test"\s*:')) { $cmds += ,@($Root, $(if ($IsWindows -ne $false) { 'npm.cmd' } else { 'npm' }), 'test --silent') }
    }
    foreach ($c in $cmds) {
      if ($c -is [string]) { $c = @($Root, ($c -split ' ', 2)[0], ($c -split ' ', 2)[1]) }
      $exe = Get-Exe $c[1]; if (-not $exe) { Write-Log "略過：找不到 $($c[1])"; continue }
      $script:WorkDir = $c[0]
      $r = Invoke-Bounded $exe @($c[2]) $Cfg.testTimeoutSec
      Write-Log "測試 $($c[1]) $($c[2]) => exit $($r[0])"
      if ($r[0] -ne 0) { $msgs += "測試失敗（$($c[1]) $($c[2])，exit $($r[0])）：$($r[1])" }
    }
  }
  return $msgs
}

# ---- 主流程 ----
if (-not $Cfg.enabled) { if ($Tool -eq 'cursor' -and $Event -like 'before*') { Out-Json @{ permission = 'allow' } }; Exit-Hook }
try { $in = $Raw | ConvertFrom-Json } catch { Stop-Unchecked '無法解析輸入' }
if ($Tool -eq 'claude' -and $Event -eq 'PreToolUse' -and -not ($in -and $in.tool_name)) { Stop-Unchecked '輸入沒有工具名稱' }
$script:Cwd = if ($in.cwd) { [string]$in.cwd } else { $Root }
$Note = '（hook 只是自動檢查，不代表驗收完成；驗收須由獨立的驗證代理執行）'

try {
  switch ("$Tool/$Event") {
    'cursor/beforeShellExecution' {
      $d = Test-Shell ([string]$in.command) ([string]$in.cwd) $false; Write-Log "$($d[0]) $($in.command)"
      if ($d[0] -eq 'allow') { Out-Json @{ permission = 'allow' } }
      else { Out-Json @{ permission = $d[0]; user_message = "AI Dev hook：$($d[1])"; agent_message = "此指令被專案 hook 判定為「$($d[1])」（$($d[0])）。不要繞過或停用 hook，請改用安全做法或請使用者手動執行。" } }
    }
    'cursor/beforeReadFile' {
      if (Test-SecretPath ([string]$in.file_path)) { Write-Log "deny read $($in.file_path)"; Out-Json @{ permission = 'deny'; user_message = "AI Dev hook：已阻擋讀取機密檔 $($in.file_path)" } }
      else { Out-Json @{ permission = 'allow' } }
    }
    'cursor/afterFileEdit' { $f = Invoke-EditChecks ([string]$in.file_path); Write-Log "edit $($in.file_path) 發現 $($f.Count) 項" }
    'cursor/stop' {
      $m = Invoke-StopChecks; Write-Log "stop status=$($in.status) 問題 $($m.Count) 項"
      if ($m.Count -and $in.status -eq 'completed') { Out-Json @{ followup_message = "自動檢查發現下列問題，請修正後再結束$Note：`n- " + ($m -join "`n- ") } } else { Out-Json @{} }
    }
    'claude/PreToolUse' {
      $ti = $in.tool_input; $path = [string]$(if ($ti.file_path) { $ti.file_path } elseif ($ti.notebook_path) { $ti.notebook_path } else { $ti.path })
      if ($in.tool_name -in 'Bash','PowerShell') {
        $d = Test-Shell ([string]$ti.command) ([string]$in.cwd) ($in.tool_name -eq 'PowerShell'); Write-Log "$($d[0]) $($ti.command)"
        if ($d[0] -ne 'allow') { Out-Json @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = $d[0]; permissionDecisionReason = "AI Dev hook：$($d[1])。不要繞過或停用 hook，請改用安全做法或請使用者手動執行。" } } }
      } elseif ($in.tool_name -in 'Edit','Write','MultiEdit','NotebookEdit' -and (Test-ProtectedPath $path)) {
        Write-Log "deny protected $path"
        Out-Json @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = 'deny'; permissionDecisionReason = "AI Dev hook：角色 $($Cfg.role) 不可修改 $path（BDD 情境、hook 設定與 CI 流程只能由高階模型或使用者修改；情境有問題請回報 SPEC_CONFLICT）。" } }
      } elseif ($in.tool_name -in 'Edit','Write','MultiEdit' -and (Test-BoardPath ([string]$ti.file_path))) {
        $errs = try { $job = Start-OldBoard $path; @(Test-BoardText (Get-EditedText $ti $in.tool_name) $job $(if (Test-Path -LiteralPath $path) { [IO.File]::ReadAllText($path) })) } catch { @("無法驗證 board.json 修改：$($_.Exception.Message)") }
        if ($errs.Count) { Write-Log "deny board $($errs.Count)"; Out-Json @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = 'deny'; permissionDecisionReason = "AI Dev hook：board.json 修改不符規則（未寫入）：`n- " + (($errs | Select-Object -First 15) -join "`n- ") } } }
      } elseif (Test-SecretPath $path) {
        Write-Log "deny $($in.tool_name) $path"
        Out-Json @{ hookSpecificOutput = @{ hookEventName = 'PreToolUse'; permissionDecision = 'deny'; permissionDecisionReason = 'AI Dev hook：禁止讀寫機密檔（.env、金鑰、憑證）。' } }
      }
    }
    'claude/PostToolUse' {
      $f = @(Invoke-EditChecks ([string]$in.tool_input.file_path)); Write-Log "edit $($in.tool_input.file_path) 發現 $($f.Count) 項"
      if ($f.Count) { Out-Json @{ decision = 'block'; reason = "自動檢查發現問題，請修正：`n- " + ($f -join "`n- ") } }
    }
    'claude/Stop' {
      if ($in.stop_hook_active) { Write-Log 'stop（已由 hook 續跑過，不再阻擋）'; Exit-Hook }
      $m = Invoke-StopChecks; Write-Log "stop 問題 $($m.Count) 項"
      if ($m.Count) { Out-Json @{ decision = 'block'; reason = "結束前自動檢查未通過，請修正$Note：`n- " + ($m -join "`n- ") } }
    }
    default { Write-Log 'event' }
  }
} catch {
  Stop-Unchecked $_.Exception.Message
}
Exit-Hook
