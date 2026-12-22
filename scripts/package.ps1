# Build a distributable package of Grid-Mon (Windows x64).
#
#   powershell -ExecutionPolicy Bypass -File scripts\package.ps1 [-SkipTests]
#
# Output: dist\Grid-Mon-<version>-windows-x64\ and dist\Grid-Mon-<version>-windows-x64.zip
# Contents: grid-mon.exe, grid-mon-cli.exe, README.md, README.en.md, LICENSE, THIRD-PARTY-LICENSES.txt,
#           docs\*.md, examples\recipes\*.json
# THIRD-PARTY-LICENSES.txt is regenerated from Cargo.lock when cargo-about is installed
# (cargo install --locked cargo-about --features cli); otherwise the committed file is used.
# (Messages are ASCII so the script also runs on Windows PowerShell 5.1 without a BOM.)
param([switch]$SkipTests)
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Invoke-Step($label, [scriptblock]$block) {
    Write-Host "==> $label"
    & $block
    if ($LASTEXITCODE -ne 0) { throw "$label failed (exit code $LASTEXITCODE)" }
}

$versionMatch = Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1
if (-not $versionMatch) { throw "Failed to parse version from Cargo.toml" }
$version = $versionMatch.Matches[0].Groups[1].Value
$name = "Grid-Mon-$version-windows-x64"
$out = Join-Path $root "dist\$name"
$zip = "$out.zip"

if (-not $SkipTests) {
    Invoke-Step "cargo test (release)" { cargo test --workspace --release --quiet }
}
Invoke-Step "cargo build --release" { cargo build --release --quiet }

if (Get-Command cargo-about -ErrorAction SilentlyContinue) {
    Invoke-Step "cargo about (third-party licenses)" {
        # Windows PowerShell 5.1 turns redirected stderr into a terminating error under "Stop";
        # rely on the exit code (checked by Invoke-Step) instead.
        $ErrorActionPreference = "Continue"
        cargo about generate --fail about.hbs -o THIRD-PARTY-LICENSES.txt 2>$null
    }
} else {
    Write-Host "==> cargo-about not found: using the committed THIRD-PARTY-LICENSES.txt"
}

Write-Host "==> collect files into $out"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force (Join-Path $out "docs"), (Join-Path $out "examples\recipes") | Out-Null
Copy-Item target\release\grid-mon.exe, target\release\grid-mon-cli.exe, README.md, README.en.md, LICENSE, THIRD-PARTY-LICENSES.txt $out
Copy-Item docs\*.md (Join-Path $out "docs")
Copy-Item examples\recipes\*.json (Join-Path $out "examples\recipes")

# Smoke test of the packaged CLI: version, and an MCP handshake.
Invoke-Step "smoke test: --version" { & (Join-Path $out "grid-mon-cli.exe") --version }
$handshake = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}' |
    & (Join-Path $out "grid-mon-cli.exe") mcp
if ($LASTEXITCODE -ne 0 -or $handshake -notmatch '"serverInfo"') {
    throw "smoke test: MCP handshake failed (exit $LASTEXITCODE): $handshake"
}
Write-Host "    MCP handshake OK"

Write-Host "==> create $zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $out -DestinationPath $zip

$size = [Math]::Round((Get-Item $zip).Length / 1MB, 1)
Write-Host ""
Write-Host "Done: $zip ($size MB)"
