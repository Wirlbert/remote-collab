<#
.SYNOPSIS
  Claude Code × Codex 自動協作迴圈：Codex 實作 → 品質閘門 → Claude 審查 → 不通過則回饋 Codex。

.EXAMPLE
  ./scripts/agent-loop.ps1 -Change add-session-and-screen-share
  ./scripts/agent-loop.ps1 -Change add-session-and-screen-share -MaxRounds 5 -SkipGates
#>
param(
    [Parameter(Mandatory)] [string] $Change,
    [int] $MaxRounds = 3,
    [switch] $SkipGates,
    # 跳過第一輪的 Codex 實作，直接從品質閘門 + Claude 審查開始（上一次迴圈中斷在審查時用）
    [switch] $StartWithReview
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$ChangeDir = Join-Path $Root "openspec/changes/$Change"
if (-not (Test-Path $ChangeDir)) { throw "找不到 change：$ChangeDir" }

$LogDir = Join-Path $Root ".agent-logs/$Change"
New-Item -ItemType Directory -Force $LogDir | Out-Null
$Review = Join-Path $ChangeDir 'review.md'

# 在 change 分支上工作
$branch = "change/$Change"
$current = git rev-parse --abbrev-ref HEAD
if ($current -ne $branch) {
    if (git branch --list $branch) { git switch $branch } else { git switch -c $branch }
}

function Invoke-Gates {
    if ($SkipGates -or -not (Test-Path (Join-Path $Root 'Cargo.toml'))) { return $true }
    $out = Join-Path $LogDir "gates.log"
    Remove-Item $out -ErrorAction SilentlyContinue
    foreach ($cmd in @(
            { cargo fmt --all -- --check },
            { cargo clippy --workspace --all-targets -- -D warnings },
            { cargo test --workspace })) {
        & $cmd *>> $out
        if ($LASTEXITCODE) { return $false }
    }
    foreach ($pkg in @('apps/desktop', 'services/signaling-worker')) {
        if (-not (Test-Path (Join-Path $Root "$pkg/package.json"))) { continue }
        foreach ($script in @('lint', 'test')) {
            pnpm -C $pkg $script *>> $out
            if ($LASTEXITCODE) { return $false }
        }
    }
    return $true
}

# Codex 的 workspace-write 沙箱會把 .git 設為唯讀；它改在獨立 git 副本 commit 並匯出 bundle。
# 這裡把 bundle 的提交匯回本 repo 的分支（工作區檔案已由 Codex 直接寫好，只移動分支指標與索引）。
$Bundle = Join-Path $Root ".agent-logs/$Change.bundle"
function Import-CodexBundle {
    if (-not (Test-Path $Bundle)) { return }
    git bundle verify -q $Bundle 2>$null
    if ($LASTEXITCODE) { Write-Warning "bundle 驗證失敗，略過匯入：$Bundle"; return }
    git fetch -q $Bundle "refs/heads/$branch`:refs/codex/import"
    git merge-base --is-ancestor HEAD refs/codex/import
    if ($LASTEXITCODE) { throw "bundle 的提交不是目前分支的延伸，請人工處理：$Bundle" }
    git reset -q refs/codex/import
    $dirty = git status --porcelain
    if ($dirty) { Write-Warning "匯入 bundle 後工作區與提交不一致：`n$dirty" }
    Remove-Item $Bundle
    Write-Host "已匯入 Codex 提交：$(git log --oneline -1)"
}

# 預檢 Claude CLI 登入狀態，避免 Codex 跑完幾十分鐘後才在審查時失敗
$probe = claude -p '只回覆 OK' 2>&1 | Out-String
if ($LASTEXITCODE -or $probe -match 'Failed to authenticate|401|expired') {
    throw "Claude CLI 無法使用（$($probe.Trim())）。請先在終端機執行 claude 並用 /login 重新登入。"
}

for ($round = 1; $round -le $MaxRounds; $round++) {
  if (-not ($StartWithReview -and $round -eq 1)) {
    Write-Host "=== 第 $round 輪：Codex 實作 ===" -ForegroundColor Cyan

    $feedback = ''
    if ((Test-Path $Review) -and ((Get-Content $Review -TotalCount 1) -match 'FAIL')) {
        $feedback = "上一輪 Claude 的審查未通過，請先逐條修正 openspec/changes/$Change/review.md 列出的問題，再繼續未完成的任務。"
    }
    $gateLog = Join-Path $LogDir 'gates.log'
    if ((Test-Path $gateLog) -and $round -gt 1) {
        $feedback += "`n上一輪品質閘門輸出（若有錯誤請修正）見 .agent-logs/$Change/gates.log。"
    }

    $codexPrompt = @"
使用 openspec-apply-change 技能實作 OpenSpec change「$Change」。
嚴格遵守 AGENTS.md。一個任務一個 commit；每個 commit 前跑完品質閘門。
若 .git 因沙箱無法寫入：在 .agent-logs/change.git 維護一份 clone，於同名分支 $branch commit，
結束前以 git bundle create .agent-logs/$Change.bundle $branch 匯出（必須是目前 HEAD 的延伸），腳本會自動匯入。
$feedback
全部可自動完成的任務做完後停止，最後輸出：已完成任務清單、待手動驗證項目、遇到的阻礙。
"@
    codex exec -C $Root -s workspace-write `
        -c 'sandbox_workspace_write.network_access=true' `
        -o (Join-Path $LogDir "codex-round$round.md") $codexPrompt
    if ($LASTEXITCODE) { throw "Codex 執行失敗（exit $LASTEXITCODE）" }
    Import-CodexBundle
  }

    Write-Host "=== 第 $round 輪：品質閘門 ===" -ForegroundColor Cyan
    $gatesOk = Invoke-Gates
    if (-not $gatesOk) { Write-Warning "品質閘門未通過，交回 Codex 修正"; continue }

    Write-Host "=== 第 $round 輪：Claude 審查 ===" -ForegroundColor Cyan
    Remove-Item $Review -ErrorAction SilentlyContinue   # 避免讀到上一輪的舊結論
    $summary = Get-ChildItem $LogDir -Filter 'codex-round*.md' | Sort-Object LastWriteTime | Select-Object -Last 1
    $claudePrompt = @"
使用 openspec-verify-change 技能審查 change「$Change」的實作（Codex 最近一輪的實作摘要見 .agent-logs/$Change/$($summary.Name)）。
依 CLAUDE.md 規則把結論寫入 openspec/changes/$Change/review.md，第一行必須是 VERDICT: PASS 或 VERDICT: FAIL。
標註「待手動驗證」的任務不算 FAIL，但要列在 review.md 的「待手動驗證」段落。
"@
    claude -p $claudePrompt `
        --permission-mode acceptEdits `
        --allowedTools 'Read' 'Grep' 'Glob' 'Edit' 'Write' 'Bash(openspec *)' 'Bash(cargo *)' 'Bash(git diff*)' 'Bash(git log*)' 'Bash(git status*)' `
        *> (Join-Path $LogDir "claude-round$round.log")

    if (-not (Test-Path $Review)) { throw "Claude 沒有產出 review.md，見 .agent-logs/$Change/claude-round$round.log" }
    $verdict = Get-Content $Review -TotalCount 1
    Write-Host $verdict
    if ($verdict -notmatch 'PASS') {
        git add $Review; git commit -q -m "$Change`: review FAIL (round $round)"
    }
    if ($verdict -match 'PASS') {
        git add $Review; git commit -m "$Change`: review PASS (round $round)" | Out-Null
        Write-Host "審查通過。下一步：手動驗證項目確認後，執行 /openspec-archive-change $Change 並合併 $branch。" -ForegroundColor Green
        exit 0
    }
}

Write-Warning "已達 $MaxRounds 輪仍未通過，請人工查看 $Review 與 .agent-logs/$Change/"
exit 1
