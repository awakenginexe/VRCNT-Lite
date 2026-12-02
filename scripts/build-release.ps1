$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

$version = (Get-Content -Raw package.json | ConvertFrom-Json).version
$metadata = cargo metadata --manifest-path src-tauri/Cargo.toml --format-version 1 --locked --no-deps | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $metadata.packages[0].version -ne $version) {
    throw 'The npm and Cargo versions must match before building a release.'
}
$tags = gh api --paginate 'repos/awakenginexe/VRCNT-Lite/releases?per_page=100' --jq '.[] | select(.draft == false and .prerelease == false) | .tag_name'
if ($LASTEXITCODE -ne 0) { throw 'Could not read the published GitHub releases.' }
$stableVersion = [version]($version -replace '[-+].*$', '')
$previous = $tags | Where-Object { $_ -cmatch '^v\d+\.\d+\.\d+$' } |
    ForEach-Object { [version]$_.Substring(1) } | Where-Object { $_ -lt $stableVersion } |
    Sort-Object -Descending | Select-Object -First 1
if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    $key = Join-Path $env:USERPROFILE '.tauri/vrcnt-lite-updater.key'
    Import-Module "$PSHOME/Modules/Microsoft.PowerShell.Security"
    $password = Get-Content -Raw -LiteralPath "$key.password.dpapi" | ConvertTo-SecureString
    $env:TAURI_SIGNING_PRIVATE_KEY = $key
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [Net.NetworkCredential]::new('', $password).Password
}

$target = 'x86_64-pc-windows-msvc'
node node_modules/@tauri-apps/cli/tauri.js build --ci --target $target --config src-tauri/tauri.release.conf.json -- --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$folder = Join-Path $metadata.target_directory "$target/release/bundle/nsis"
$installer = Get-Item -LiteralPath (Join-Path $folder "VRCNT-Lite_${version}_x64-setup.exe")
$signature = (Get-Content -Raw -LiteralPath "$($installer.FullName).sig").Trim()
$manifest = @{
    version = $version
    previousVersion = if ($previous) { $previous.ToString() } else { $null }
    platforms = @{
        'windows-x86_64' = @{
            url = "https://github.com/awakenginexe/VRCNT-Lite/releases/download/v$version/$($installer.Name)"
            signature = $signature
        }
    }
}
[IO.File]::WriteAllText((Join-Path $folder 'latest.json'), ($manifest | ConvertTo-Json -Depth 4))
Write-Output "Release files are in $folder"
