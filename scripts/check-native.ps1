[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$EvidenceDir,
    [switch]$Flows,
    [ValidateRange(1,600)][int]$TimeoutSeconds = 120
)
# Each run gets a new directory. Prior screenshots or markers can never pass the next run.
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$base = [System.IO.Path]::GetFullPath($EvidenceDir)
$run = Join-Path $base ([guid]::NewGuid().ToString('N'))
[void][System.IO.Directory]::CreateDirectory($run)
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
$modes = if ($Flows) { @('regular','compact','watch-seed','watch-remove','watch-clear','watch-empty') } else { @('production') }
foreach ($mode in $modes) {
    $watchPhase = $mode.StartsWith('watch-')
    $phase=if($watchPhase){$mode.Substring(6)}else{''}
    $out = Join-Path $run $mode
    [void][System.IO.Directory]::CreateDirectory($out)
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $exe
    $info.WorkingDirectory = $out
    $info.Arguments = if ($watchPhase) { "--verify-native --flow --qa-watch=$phase" } elseif ($Flows) { "--verify-native --flow --$mode" } else { '--verify-native' }
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    # A developer-tool PATH can mask missing dependencies on the user's ordinary Windows machine.
    if ($env:SystemRoot) {
        $info.EnvironmentVariables['PATH'] = (Join-Path $env:SystemRoot 'System32') + ';' + $env:SystemRoot
    }
    $info.WindowStyle = [Diagnostics.ProcessWindowStyle]::Hidden
    $info.RedirectStandardError = $true
    $info.RedirectStandardOutput = $true
    # Change only the child's environment. Never inspect a credential or user's Candel profile.
    $info.EnvironmentVariables['CANDEL_DATA_DIR'] = if ($watchPhase) { Join-Path $run 'qa-watch-restarts' } else { Join-Path $out 'data' }
    foreach ($name in @('TWELVE_DATA_API_KEY','CANDEL_UPSTREAM_SYMBOL','SEC_USER_AGENT',
                         'CANDEL_SEC_USER_AGENT','OPENAI_API_KEY','ANTHROPIC_API_KEY',
                         'GEMINI_API_KEY','OPENROUTER_API_KEY','OLLAMA_HOST')) {
        $info.EnvironmentVariables.Remove($name)
    }
    if ($Flows) {
        # An erroneous provider fetch must not become an authenticated or public network test.
        foreach ($proxy in @('HTTP_PROXY','HTTPS_PROXY','ALL_PROXY')) {
            $info.EnvironmentVariables[$proxy] = 'http://127.0.0.1:1'
        }
        $info.EnvironmentVariables['NO_PROXY'] = '127.0.0.1,localhost,::1'
    }
    $proc = [Diagnostics.Process]::Start($info)
    try {
        $stderr = $proc.StandardError.ReadToEndAsync()
        $stdout = $proc.StandardOutput.ReadToEndAsync()
        $clock=[Diagnostics.Stopwatch]::StartNew()
        [int64]$sampledWorking=0; [int64]$reportedPeakWorking=0; [int64]$sampledPrivate=0; $samples=0
        while (-not $proc.WaitForExit(75)) {
            if ($clock.Elapsed.TotalSeconds -ge $TimeoutSeconds) {
                try { $proc.Kill() } catch [System.InvalidOperationException] {}
                throw "Hidden native $mode verification timed out."
            }
            try {
                $proc.Refresh(); $sampledWorking=[Math]::Max($sampledWorking,[int64]$proc.WorkingSet64)
                $reportedPeakWorking=[Math]::Max($reportedPeakWorking,[int64]$proc.PeakWorkingSet64)
                $sampledPrivate=[Math]::Max($sampledPrivate,[int64]$proc.PrivateMemorySize64); $samples++
            } catch [System.InvalidOperationException] { # Process may have exited between samples.
            }
        }
        $clock.Stop()
        [ordered]@{mode=$mode; executable_sha256=$hash; elapsed_ms=$clock.ElapsedMilliseconds; interval_ms=75
          samples=$samples; max_sampled_working_set_bytes=$sampledWorking; os_reported_peak_working_set_bytes=$reportedPeakWorking
          max_sampled_private_bytes=$sampledPrivate; note='This isolated process and scenario only; includes framework overhead, not system/GPU usage or a memory guarantee.'
        } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $out 'process-measurements.json') -Encoding utf8
        [IO.File]::WriteAllText((Join-Path $out 'stderr.txt'), $stderr.GetAwaiter().GetResult())
        [IO.File]::WriteAllText((Join-Path $out 'stdout.txt'), $stdout.GetAwaiter().GetResult())
        if ($proc.ExitCode -ne 0) { throw "Hidden native $mode verification exited $($proc.ExitCode). See $out." }
    } finally { $proc.Dispose() }
    if ($watchPhase) {
        $path=Join-Path $out "target/native-v3-qa/watch-$phase-pass.txt"
        if (-not(Test-Path -LiteralPath $path -PathType Leaf)){throw "No cross-process watchlist assertion for $phase."}
        Write-Output ("Watchlist "+(Get-Content -LiteralPath $path -Raw).Trim())
    } elseif ($Flows) {
        $marker = Join-Path $out "target/native-v3-qa/inputs/flow-$mode-pass.txt"
        if (-not (Test-Path -LiteralPath $marker -PathType Leaf)) { throw "Flow assertions did not complete for $mode." }
        $frames = @(Get-ChildItem -LiteralPath (Join-Path $out "target/native-v3-qa/$mode") -Filter 'flow-*.png' -File)
        if ($frames.Count -lt 16) { throw "Missing offscreen frames for $mode." }
        foreach ($frame in $frames) {
            $stream = [IO.File]::OpenRead($frame.FullName)
            try {
                $buf = New-Object byte[] 8
                if ($stream.Read($buf, 0, 8) -ne 8 -or [BitConverter]::ToString($buf) -ne '89-50-4E-47-0D-0A-1A-0A') {
                    throw "Not a PNG: $($frame.Name)"
                }
            } finally { $stream.Dispose() }
        }
        Write-Output "$mode : $($frames.Count) offscreen frames, all flow assertions passed."
    } else { Write-Output 'Production binary: hidden GPUI cold start and draw exited normally.' }
}
Write-Output "SHA256 $hash"
Write-Output "Evidence: $run"
