[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Workspace,
    [Parameter(Mandatory)][string]$TargetDir,
    [Parameter(Mandatory)][string]$EvidenceDir,
    [string]$ExpectedCommit,
    [string]$Toolchain,
    [switch]$Offline,
    [switch]$Flows
)
# A failed cargo command must never leave yesterday's binary looking verified.
# Build and copy only an executable reported by *this successful Cargo invocation*.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Workspace).Path
$target = [System.IO.Path]::GetFullPath($TargetDir)
$evidence = [System.IO.Path]::GetFullPath($EvidenceDir)
$name = if ($Flows) { 'qa' } else { 'production' }
$run = Join-Path $evidence ([guid]::NewGuid().ToString('N'))
[void][System.IO.Directory]::CreateDirectory($run)
$head=(& git -C $root rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or ($ExpectedCommit -and $head -ne $ExpectedCommit)) { throw "Unexpected source revision. Actual: $head" }
$status = @(& git -C $root status --porcelain --untracked-files=normal)
if ($LASTEXITCODE -ne 0 -or $status.Count -gt 0) { throw "Verification requires a clean source revision: $head" }
$cmd = @()
if ($Toolchain) { $cmd += "+$Toolchain" }
$cmd += @('build','--locked','--release','--target-dir',$target,'--message-format=json-render-diagnostics','-p','candel-desktop')
if ($Offline) { $cmd += '--offline' }
if ($Flows) { $cmd += @('--features','native-qa') }
$jsonLog = Join-Path $run 'cargo-output.jsonl'
$errorLog = Join-Path $run 'cargo-stderr.txt'
Push-Location -LiteralPath $root
try {
    & cargo @cmd 1> $jsonLog 2> $errorLog
    if ($LASTEXITCODE -ne 0) { throw "Compilation failed ($LASTEXITCODE). No binary was copied or run. See $errorLog." }
} finally { Pop-Location }
$matchesInBuild = @(Get-Content -LiteralPath $jsonLog | ForEach-Object {
    $record=$_ | ConvertFrom-Json
    if ($record.reason -eq 'compiler-artifact' -and $record.target.name -eq 'candel-desktop' -and
        $record.target.kind -contains 'bin' -and $record.executable) { $record.executable }
})
if ($matchesInBuild.Count -ne 1) { throw 'Cargo did not attest exactly one matching desktop executable.' }
$binary=(Resolve-Path -LiteralPath $matchesInBuild[0]).Path
$after=(& git -C $root rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $after -ne $head -or @(& git -C $root status --porcelain --untracked-files=normal).Count -gt 0) {
    throw 'Source changed during build; no binary has been verified.'
}
$snapshot=Join-Path $run ("candel-desktop-$name.exe")
Copy-Item -LiteralPath $binary -Destination $snapshot
$hash=(Get-FileHash -LiteralPath $snapshot -Algorithm SHA256).Hash.ToLowerInvariant()
$manifest=[ordered]@{ commit=$head; kind=$name; sha256=$hash; executable=[System.IO.Path]::GetFileName($snapshot); verified=$false }
$manifestPath=Join-Path $run 'desktop-manifest.json'
$manifest | ConvertTo-Json | Set-Content -LiteralPath $manifestPath -Encoding utf8
& (Join-Path $PSScriptRoot 'check-native.ps1') -Executable $snapshot -EvidenceDir $run -Flows:$Flows
$manifest.verified=$true
$manifest | ConvertTo-Json | Set-Content -LiteralPath $manifestPath -Encoding utf8
Write-Output "Committed tree: $head | $name | $hash"
Write-Output "Verified binary: $snapshot"
