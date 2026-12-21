#requires -Version 7.2
$ErrorActionPreference = 'Stop'
$worker = Split-Path -Parent $PSScriptRoot
$previousGrace = $env:SIGNALING_RESUME_GRACE_SECS
$previousUrl = $env:SIGNALING_URL
$server = $null
$state = ".wrangler/conformance-$([guid]::NewGuid())"
Push-Location $worker
try {
    if ([Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners().Port -contains 8787) {
        throw 'Port 8787 is already in use. Refusing to test an existing service.'
    }
    # A fresh SQLite store prevents failed joins from leaking across runs.
    $server = Start-Job -WorkingDirectory $worker -ArgumentList $state -ScriptBlock {
        param($storage)
        $env:WRANGLER_REGISTRY_PATH = Join-Path $PWD "$storage/registry"
        pnpm exec wrangler dev --var RESUME_GRACE_MS:5000 --port 8787 --ip 127.0.0.1 --local --persist-to $storage --show-interactive-dev-session=false 2>&1 | ForEach-Object { $_.ToString() }
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        if ($server.State -ne 'Running') {
            throw 'Wrangler exited before the service became ready'
        }
        if ($timer.Elapsed.TotalSeconds -gt 45) { throw 'Wrangler did not become ready on port 8787' }
        try {
            $probe = Invoke-WebRequest http://127.0.0.1:8787/ws -SkipHttpErrorCheck -TimeoutSec 2 -NoProxy
            if ($probe.StatusCode -eq 426) { break }
        } catch [System.Net.Http.HttpRequestException], [System.Threading.Tasks.TaskCanceledException] {
            # The dev server is still starting.
        }
        Start-Sleep -Milliseconds 200
    }
    $env:SIGNALING_URL = 'ws://127.0.0.1:8787/ws'
    $env:SIGNALING_RESUME_GRACE_SECS = "5"
    cargo test -p signaling --test conformance -- --test-threads=1
    if ($LASTEXITCODE) { throw "Conformance tests failed with code $LASTEXITCODE" }
} catch {
    if ($server) { Receive-Job $server }
    throw
} finally {
    $env:SIGNALING_RESUME_GRACE_SECS = $previousGrace
    $env:SIGNALING_URL = $previousUrl
    Pop-Location
    if ($server) {
        Stop-Job $server
        Remove-Job $server
    }
    $store = Join-Path $worker $state
    if (Test-Path -LiteralPath $store) {
        $resolved = (Resolve-Path -LiteralPath $store).Path
        if ($resolved -eq [IO.Path]::GetFullPath($store)) {
            # workerd may still be releasing its SQLite handles after the job stops.
            for ($attempt = 0; ; $attempt++) {
                try {
                    Remove-Item -LiteralPath $resolved -Recurse -Force
                    break
                } catch [System.IO.IOException] {
                    if ($attempt -ge 20) { throw }
                    Start-Sleep -Milliseconds 200
                }
            }
        }
    }
}
