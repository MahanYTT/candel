# Private Windows x64 candidate

This produces an **unsigned portable ZIP** from an exact, clean Git checkout. It is not the Inno Setup installer or a published release. Keep private node data separate from program files; the ZIP includes a short user guide.

## Stage and verify

Use PowerShell on x64 Windows with Git, Python 3.11 or later, the stable MSVC Rust toolchain, the native Windows build prerequisites (including the Windows SDK shader compiler), and the locked Cargo dependencies already available offline. Build outputs, the package and verification receipts must live **outside** the checkout. The commands create fresh output and evidence folders and can reuse compiled Cargo artifacts. If this checkout needs an explicit shader compiler path, set `GPUI_FXC_PATH` as described in the native build instructions.

```powershell
$root = (git rev-parse --show-toplevel).Trim()
$sha  = (git rev-parse HEAD).Trim()
$base = Join-Path $env:LOCALAPPDATA 'Candel-Private-Builds'
$target = Join-Path $base 'target'
New-Item -ItemType Directory -Force -Path $target | Out-Null
$run   = Join-Path $base ([guid]::NewGuid().ToString('N'))
$out   = Join-Path $run ('Candel-Windows-x64-' + $sha.Substring(0,12))
$proof = Join-Path $run 'proof'

python -B "$root/scripts/stage_windows_candidate.py" --workspace $root --expected-commit $sha --target-dir $target --out $out --evidence-dir $proof
if ($LASTEXITCODE -ne 0) { throw 'Staging failed.' }

$receipts = @(Get-ChildItem -LiteralPath $proof -Recurse -Filter delivery.json -File)
if ($receipts.Count -ne 1) { throw 'Expected one delivery receipt.' }
$receipt = Get-Content -Raw -LiteralPath $receipts[0].FullName | ConvertFrom-Json
python -B "$root/scripts/verify_windows_candidate.py" --archive $receipt.zip --expected-sha256 $receipt.zip_sha256 --workspace $root --expected-commit $sha --evidence-dir (Join-Path $run 'independent-proof')
if ($LASTEXITCODE -ne 0) { throw 'Extracted candidate verification failed.' }
Get-FileHash -LiteralPath $receipt.zip -Algorithm SHA256
```

Staging builds the shipping-feature native app, CLI and node from the same commit. The independent verifier checks the ZIP before fresh extraction, file hashes, source identity, CLI behavior, a real offscreen native launch and the node's loopback routes. The optional `scripts/qa-packaged-browser.py` exercises the extracted node with Playwright and a headless browser; run it with `--help` for its required inputs. These tests are on the current Windows machine, not a clean-OS install, signature or independent attestation. When verifying a received package, obtain the expected digest independently; a matching receipt bundled by an unknown sender cannot authenticate that sender.