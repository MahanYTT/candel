[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$EvidenceDir,
    [ValidateSet('AAPL','TWSE','TWSE-ISSUER')][string]$Source='AAPL',
    [ValidateRange(1,360)][int]$TimeoutSeconds=180
)
# Explicit opt-in; no live feed requests run in ordinary CI. Only the provider's
# published single-symbol demonstration access is used. No actual user session is inherited.
$ErrorActionPreference='Stop'
$binary=(Resolve-Path -LiteralPath $Executable).Path
$out=Join-Path ([IO.Path]::GetFullPath($EvidenceDir)) ([guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($out)
$start=[Diagnostics.ProcessStartInfo]::new()
$start.FileName=$binary
$start.Arguments=switch($Source){'TWSE'{'--verify-native --live-public-twse'} 'TWSE-ISSUER'{'--verify-native --live-public-twse-openfigi'} default{'--verify-native --live-public-market'}}
$start.WorkingDirectory=$out
$start.CreateNoWindow=$true
$start.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
$start.UseShellExecute=$false
$start.RedirectStandardError=$true
$start.RedirectStandardOutput=$true
$start.EnvironmentVariables['CANDEL_DATA_DIR']=Join-Path $out 'private-qa-data'
foreach($n in @('TWELVE_DATA_API_KEY','CANDEL_UPSTREAM_SYMBOL','SEC_USER_AGENT','CANDEL_SEC_USER_AGENT',
   'OPENAI_API_KEY','ANTHROPIC_API_KEY','GEMINI_API_KEY','OPENROUTER_API_KEY','OLLAMA_HOST',
   'SMTP_PASSWORD','SMTP_USERNAME')) {$start.EnvironmentVariables.Remove($n)}
$p=[Diagnostics.Process]::Start($start)
try {
    $stdout=$p.StandardOutput.ReadToEndAsync()
    $stderr=$p.StandardError.ReadToEndAsync()
    if(-not $p.WaitForExit($TimeoutSeconds*1000)){ $p.Kill(); throw 'The verification did not finish in time.' }
    [IO.File]::WriteAllText((Join-Path $out 'stdout.txt'),$stdout.GetAwaiter().GetResult())
    [IO.File]::WriteAllText((Join-Path $out 'stderr.txt'),$stderr.GetAwaiter().GetResult())
    $pf=switch($Source){'TWSE'{'public-twse-proof.json'} 'TWSE-ISSUER'{'public-twse-openfigi-proof.json'} default{'public-market-proof.json'}}
    $proof=Join-Path $out ('target/native-v3-qa/'+$pf)
    if(-not(Test-Path -LiteralPath $proof -PathType Leaf)){throw "No provider provenance returned. Evidence: $out"}
    $report=Get-Content -LiteralPath $proof -Encoding utf8 -Raw | ConvertFrom-Json
    if($p.ExitCode -ne 0){throw "Public single-stock flow failed ($($p.ExitCode)): $($report.stage_error). See $proof"}
    $valid=switch($Source) {
        'AAPL' {$report.scope.history_bars -ge 1 -and $report.scope.currency -eq 'USD'}
        'TWSE' {$report.scope.currency -eq 'TWD' -and $report.scope.listing -eq 'XTAI:2330' -and $report.scope.session_date -and $report.scope.live_quote -eq $false}
        'TWSE-ISSUER' {$report.scope.currency -eq 'TWD' -and $report.scope.listing -eq 'XTAI:1623' -and $report.scope.session_date -and $report.scope.live_quote -eq $false -and $report.scope.historical_chart_loaded -eq $false -and $report.scope.listing_verification.venue_figi -match '^BBG[A-Z0-9]{9}$' -and $report.scope.listing_verification.original_directory_currency_still_unknown -eq $true}
    }
    if(-not $report.passed -or -not $report.scope -or -not $valid){
        throw "The public test returned no accepted equity observations. See $proof"
    }
    Write-Output ("Public native single-symbol proof, executable SHA256 " + (Get-FileHash $binary -Algorithm SHA256).Hash)
    Get-Content -LiteralPath $proof -Encoding utf8
    Write-Output "Evidence: $out"
} finally { $p.Dispose() }
