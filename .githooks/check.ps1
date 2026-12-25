<#
 Git hooks（第 3 層強制）：pre-commit / commit-msg 共用。PowerShell 5.1 / 7 皆可。
 由 .githooks/pre-commit、.githooks/commit-msg 呼叫；安裝：scripts/install-git-hooks.ps1
 錯誤＝擋下 commit；警告＝只提示。不要用 --no-verify 跳過（AI Hooks 也會擋）。
#>
param([ValidateSet('pre-commit','commit-msg')][string]$Mode = 'pre-commit', [string]$MsgFile = '')
$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) } catch {}
. (Join-Path $PSScriptRoot 'validate-board.ps1') -Library
$errs = [Collections.Generic.List[string]]::new(); $warns = [Collections.Generic.List[string]]::new()
# git 在 stderr 的提示不是錯誤：Windows PowerShell 5.1 搭配 Stop 會把它當成例外，所以呼叫外部程式時用 Continue。
# 程式無法啟動時 $LASTEXITCODE 不會更新，所以呼叫前先設成失敗，不可沿用上一個程式的 0
function G([string[]]$a) { $ErrorActionPreference = 'Continue'; $global:LASTEXITCODE = -1; $o = & git @a 2>$null; if ($LASTEXITCODE -eq -1) { throw '無法執行 git，拒絕提交' }; if ($LASTEXITCODE -ne 0) { return $null }; return ($o -join "`n") }

if ($Mode -eq 'commit-msg') {
  $msg = (Get-Content -LiteralPath $MsgFile -Encoding UTF8 | Where-Object { $_ -notmatch '^#' } | Select-Object -First 1)
  $cc = '^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([A-Za-z0-9._/-]+\))?!?: \S.{0,99}$'
  if ($msg -notmatch $cc -and $msg -notmatch '^(Merge |Revert "|board: |fixup! |squash! )') {
    $errs.Add("commit 訊息不符合 Conventional Commits：「$msg」。格式：feat(scope): 說明 / fix: 說明 / feat!: 不相容變更")
  }
} else {
  $files = @((G @('diff', '--cached', '--name-only', '--diff-filter=ACMR')) -split "`n" | Where-Object { $_ })
  foreach ($f in $files) {
    if ([IO.Path]::GetFileName($f) -ieq 'board.json') {
      $txt = G @('show', '--no-textconv', ":$f")
      try { $d = Read-BoardJson $txt; foreach ($x in @(Test-Board $d)) { $errs.Add("${f}：$x") }
            $old = $null; $ot = G @('show', '--no-textconv', "HEAD:$f"); if ($ot) { $old = Read-BoardJson $ot; foreach ($x in @(Test-BoardBookkeeping $old $d)) { $errs.Add("${f}：$x") } } }
      catch { $errs.Add("${f}：無法解析（$($_.Exception.Message)）") }
    }
    if ($f -match '\.feature$') { $warns.Add("$f：修改了 BDD 情境，PR 需要 spec-change 標籤並由核准者審查") }
  }
  # 新增的行：不可新增 skip / only / ignore；非測試 Rust 的 unwrap 只警告
  $cur = ''; $n = 0
  foreach ($l in ((G @('diff', '--cached', '-U0', '--no-color', '--text', '--no-ext-diff', '--no-textconv')) -split "`n")) {
    if ($l -match '^\+\+\+ b/(.+)$') { $cur = $Matches[1]; continue }
    if ($l -notmatch '^\+' -or $l -match '^\+\+\+') { continue }
    if ($cur -match '\.(md|mdc|txt|html?|rst|adoc)$') { continue }   # 文件裡的範例文字不算測試
    $code = $l.Substring(1)
    if ($cur -match '\.rs$' -and $cur -notmatch '(^|/)(tests|benches)/|_test\.rs$' -and $code -match '\.(unwrap|expect)\s*\(' -and $code -notmatch '^\s*//') { $warns.Add("${cur}：新增 unwrap()/expect()（若在 #[cfg(test)] 內可忽略）：$($code.Trim())") }
    if (++$n -gt 20000) { break }
  }
  $python = Get-Command python -ErrorAction SilentlyContinue
  if (-not $python) { $errs.Add('找不到 Python，無法檢查測試停用，拒絕提交') }
  else {
    $script = Join-Path (G @('rev-parse', '--show-toplevel')) 'scripts/check_added_test_disables.py'
    $ErrorActionPreference = 'Continue'; $global:LASTEXITCODE = -1; $disableOutput = '無法執行 Python'
    $disableOutput = & $python.Source -I $script 2>&1
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne 0) { $errs.Add("測試停用檢查失敗：$($disableOutput -join ' ') ") }
  }
  # 版本同步：Cargo.toml / package.json / tauri.conf.json
  if ($files | Where-Object { $_ -match '(^|/)(Cargo\.toml|package\.json|tauri\.conf\.json)$' }) {
    $v = [ordered]@{}
    foreach ($c in 'src-tauri/Cargo.toml', 'Cargo.toml') { $t = G @('show', '--no-textconv', ":$c"); if ($t -and $t -match '(?ms)^\[package\][^\[]*?^version\s*=\s*"([^"]+)"') { $v[$c] = $Matches[1]; break } }
    $t = G @('show', '--no-textconv', ':package.json'); if ($t -and $t -match '"version"\s*:\s*"([^"]+)"') { $v['package.json'] = $Matches[1] }
    foreach ($c in 'src-tauri/tauri.conf.json', 'tauri.conf.json') { $t = G @('show', '--no-textconv', ":$c"); if ($t -and $t -match '"version"\s*:\s*"([^"]+)"') { $v[$c] = $Matches[1]; break } }
    if (@($v.Values | Select-Object -Unique).Count -gt 1) { $errs.Add('版本號不一致：' + (($v.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join '、')) }
  }
}
foreach ($w in $warns) { Write-Host "⚠ $w" }
if ($errs.Count) { foreach ($e in ($errs | Select-Object -First 30)) { Write-Host "✗ $e" }; Write-Host "（$Mode 未通過，commit 已取消。請修正後重新 commit，不要用 --no-verify。）"; exit 1 }
exit 0
