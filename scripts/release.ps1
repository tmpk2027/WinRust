# Publishes a GitHub release with a fresh WinRust.exe.
#   release.ps1 v0.2.0 [-Notes "text"]
# Rebuilds everything (build-all.ps1), pushes pending changes, tags, uploads the exe.
# For the auto-updater (src/update) it also uploads manifest.txt and manifest.sig, signed with the
# private key in %USERPROFILE%\.winrust\update-signing.key (tools/winrust-sign). Without that key the release stops.
# Finally it points bucket/winrust.json (Scoop) at the new release.
param([Parameter(Mandatory)][string]$Version, [string]$Notes)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root
# three segments only: build.rs appends the CI build number as the fourth (0.8.9.<build>);
# a four-segment version here made a five-segment file version
if ($Version -notmatch '^v\d+\.\d+\.\d+$') { throw 'version must look like v0.8.9 (build.rs appends the build number)' }
# the installer shows its own version (CARGO_PKG_VERSION) and compares it with the latest release
$toml = Get-Content "$root\Cargo.toml" -Raw
$toml = [regex]::Replace($toml, '(?m)^version = "[^"]*"', "version = `"$($Version.TrimStart('v'))`"", 1)
[IO.File]::WriteAllText("$root\Cargo.toml", $toml)
& "$PSScriptRoot\build-all.ps1"
cargo build --release -p winrust-sign; if ($LASTEXITCODE) { throw 'winrust-sign build failed' }
# signed before anything is pushed or tagged: a missing key must not leave a half-made release
$dir = Join-Path $env:TEMP "winrust-release-$Version"
if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
New-Item -ItemType Directory $dir | Out-Null
$exe = Join-Path $dir 'WinRust.exe'
Copy-Item "$root\target\release\plugin-launcher.exe" $exe -Force
# Authenticode-sign BEFORE the manifest hashes the exe (CODE_SIGNING.md). The private key
# never enters CI or the repo: set WINRUST_CODESIGN_THUMBPRINT to the maintainer cert in
# the local store, or sign the built exe with scripts/sign-exe.sh and point
# WINRUST_SIGNED_EXE at it. Unsigned releases stop here instead of shipping unsigned.
if ($env:WINRUST_SIGNED_EXE) {
    Copy-Item $env:WINRUST_SIGNED_EXE $exe -Force
} elseif ($env:WINRUST_CODESIGN_THUMBPRINT) {
    & signtool sign /sha1 $env:WINRUST_CODESIGN_THUMBPRINT /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $exe
    if ($LASTEXITCODE) { throw 'Authenticode signing failed' }
}
$sig = Get-AuthenticodeSignature $exe
if ($sig.Status -eq 'NotSigned') { throw 'WinRust.exe is not Authenticode-signed: set WINRUST_CODESIGN_THUMBPRINT or WINRUST_SIGNED_EXE (see CODE_SIGNING.md)' }
$sha = { param($p) (Get-FileHash $p -Algorithm SHA256).Hash.ToLower() }
# manifest names are the payload.txt names; the asset gets dots for spaces (GitHub would rename it that way anyway)
$lines = @('winrust-manifest 1', "version $Version", "$(& $sha $exe) WinRust.exe")
# only WinRust.exe is attached (the plugins ride inside it); the manifest lists it alone, which the auto-updater accepts
$manifest = Join-Path $dir 'manifest.txt'
[IO.File]::WriteAllText($manifest, ($lines -join "`n") + "`n", (New-Object Text.UTF8Encoding $false))
& "$root\target\release\winrust-sign.exe" sign $manifest (Join-Path $dir 'manifest.sig')
if ($LASTEXITCODE) { throw 'signing failed: is the key in %USERPROFILE%\.winrust\update-signing.key?' }
$assets = @(Get-ChildItem $dir | ForEach-Object FullName)
& "$PSScriptRoot\publish.ps1" -Message "Release $Version"
# publish.ps1 fails without stopping this script (main moved while we built): never tag a commit main does not have
$remote = "$(git ls-remote origin refs/heads/main)".Split("`t")[0]
if ($remote -ne (git rev-parse HEAD)) { throw "main on GitHub is not this commit: merge origin/main and run the release again" }
git tag $Version
git push origin $Version
if ($Notes) {
    # through a file: Windows PowerShell mangles double quotes inside a multi-line argument to a native exe
    $nf = Join-Path $env:TEMP "winrust-notes-$Version.md"
    [IO.File]::WriteAllText($nf, $Notes, (New-Object Text.UTF8Encoding $false))
    gh release create $Version @assets --repo tmpk2027/WinRust --title "WinRust $Version" --notes-file $nf
    Remove-Item $nf
}
else { gh release create $Version @assets --repo tmpk2027/WinRust --title "WinRust $Version" --generate-notes }
if ($LASTEXITCODE) { throw "gh release create failed (the tag $Version is already pushed: rerun only this step)" }
# Scoop bucket (bucket/winrust.json): point it at the release that now exists
$bucket = "$root\bucket\winrust.json"
$json = [IO.File]::ReadAllText($bucket)
$json = $json -replace '"version": "[^"]*"', "`"version`": `"$($Version.TrimStart('v'))`""
$json = $json -replace '/download/v[^/]+/', "/download/$Version/"
$json = $json -replace '"hash": "[^"]*"', "`"hash`": `"$(& $sha $exe)`""
[IO.File]::WriteAllText($bucket, $json)
& "$PSScriptRoot\publish.ps1" -Message "Scoop: $Version"
