param([switch]$CreateDesktopShortcut)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'package-support.ps1')
$exe = Join-Path $projectRoot 'target/release/dragon-rust.exe'
$receipt = [IO.File]::ReadAllText((Join-Path $projectRoot 'verification/receipt.json')) | ConvertFrom-Json
$exeHash = (Get-FileHash -LiteralPath $exe).Hash
Assert-PublicBinaryPrivacy $exe
if ($receipt.SHA256 -ne $exeHash) { throw 'Run scripts/verify.ps1 before packaging this executable' }
$info = Get-ExecutableInfo $exe
if ($info.Imports -match '(?i)(mscoree|webview|tauri|vcruntime|msvcp)') { throw 'Release must have no extra runtime dependency; check static CRT configuration' }
$distRoot = Join-Path $projectRoot 'dist'
$installed = Join-Path $distRoot 'Dragon-Pet-Rust'
$shortcutPath = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Dragon Pet Rust.lnk'
$existing = @(Get-CimInstance Win32_Process -Filter "Name = 'dragon-rust.exe'" |
    Where-Object { $_.ExecutablePath -eq (Join-Path $installed 'dragon-rust.exe') })
if ($existing.Count -gt 0) { throw 'Packaged pet is running; close it yourself before packaging. No process stopped.' }
if (Test-Path -LiteralPath $installed) {
    if (!(Test-Path -LiteralPath (Join-Path $installed 'package.json'))) { throw 'Existing destination is not an owned package' }
    $null = Assert-PackageFiles $installed
}
if ($CreateDesktopShortcut -and (Test-Path -LiteralPath $shortcutPath)) {
    $shell = New-Object -ComObject WScript.Shell
    $old = $shell.CreateShortcut($shortcutPath)
    if ($old.TargetPath -ne (Join-Path $installed 'dragon-rust.exe') -or $old.Arguments -ne '') {
        throw 'Existing Dragon Pet Rust shortcut belongs to something else; not overwritten'
    }
}

$stageParent = Join-Path $projectRoot ('verification/package-' + [Guid]::NewGuid().ToString('N'))
$stage = Join-Path $stageParent 'Dragon-Pet-Rust'
New-Item -ItemType Directory -Path $stage -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'dragon-rust.exe')
Copy-Item -LiteralPath (Join-Path $projectRoot 'assets/tray-icon.ico') -Destination (Join-Path $stage 'dragon.ico')
foreach ($name in @('LICENSE','LICENSE-Fidget')) {
    Copy-Item -LiteralPath (Join-Path $projectRoot $name) -Destination (Join-Path $stage $name)
}
Copy-Item -LiteralPath (Join-Path $projectRoot 'assets/ORIGIN.md') -Destination (Join-Path $stage 'ART-ORIGIN.txt')
Assert-EnglishQuickStart (Join-Path $projectRoot 'packaging/START-HERE.txt')
Copy-Item -LiteralPath (Join-Path $projectRoot 'packaging/START-HERE.txt') -Destination (Join-Path $stage 'START-HERE.txt')
Push-Location $projectRoot
try {
    $metadataText = (& cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc | Out-String)
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
    $runtimeChanges = @(& git status --porcelain -- src .cargo Cargo.toml Cargo.lock assets)
    if ($LASTEXITCODE -ne 0 -or $runtimeChanges.Count -gt 0) { throw 'Commit verified runtime changes before packaging' }
    $sourceCommit = (& git log -1 --format=%H -- src .cargo Cargo.toml Cargo.lock assets).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Could not identify source commit' }
} finally { Pop-Location }
$metadata = $metadataText | ConvertFrom-Json
$rootPackage = $metadata.packages | Where-Object { $_.name -eq 'dragon-rust' }
$notices = @()
foreach ($package in $metadata.packages | Where-Object { $_.name -ne 'dragon-rust' } | Sort-Object name,version) {
    $crateRoot = Split-Path -Parent $package.manifest_path
    $licenses = @(Get-ChildItem -LiteralPath $crateRoot -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE)' })
    if ($package.license_file) {
        $licenses += Get-Item -LiteralPath (Join-Path $crateRoot $package.license_file)
    }
    $licenses = @($licenses | Sort-Object FullName -Unique)
    if ($licenses.Count -eq 0) { throw "No license text found for $($package.name)" }
    $licenseDirectory = Join-Path $stage "licenses/dependencies/$($package.name)-$($package.version)"
    New-Item -ItemType Directory -Path $licenseDirectory -Force | Out-Null
    foreach ($license in $licenses) { Copy-Item -LiteralPath $license.FullName -Destination (Join-Path $licenseDirectory $license.Name) }
    $notices += [ordered]@{ Name=$package.name; Version=$package.version; License=$package.license }
}
$notices | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $stage 'licenses/dependencies.json') -Encoding UTF8
$files = @(Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName | ForEach-Object {
    [ordered]@{ Path=$_.FullName.Substring($stage.Length+1).Replace('\','/'); SHA256=(Get-FileHash -LiteralPath $_.FullName).Hash; Bytes=$_.Length }
})
[ordered]@{ Product='Dragon Pet Rust'; Version=$rootPackage.version; Architecture='windows-x64'; ArchiveFormat='zip-forward-slash-v1';
    SourceCommit=$sourceCommit; Files=$files } | ConvertTo-Json -Depth 5 |
    Set-Content -LiteralPath (Join-Path $stage 'package.json') -Encoding UTF8
$null = Assert-PackageFiles $stage

New-Item -ItemType Directory -Path $distRoot -Force | Out-Null
$bundleHash = (Get-FileHash -LiteralPath (Join-Path $stage 'package.json')).Hash.Substring(0,8).ToLowerInvariant()
$archive = Join-Path $distRoot "Dragon-Pet-Rust-$($rootPackage.version)-windows-x64-$bundleHash.zip"
if (Test-Path -LiteralPath $archive) {
    & (Join-Path $PSScriptRoot 'verify-package.ps1') -Directory $stage -Archive $archive | Out-Null
} else {
    $stagedArchive = Join-Path $stageParent 'package.zip'
    New-PackageArchive $stage $stagedArchive
    & (Join-Path $PSScriptRoot 'verify-package.ps1') -Directory $stage -Archive $stagedArchive | Out-Null
    Move-Item -LiteralPath $stagedArchive -Destination $archive
}
& (Join-Path $PSScriptRoot 'verify-package.ps1') -Directory $stage -Archive $archive | Out-Null

New-Item -ItemType Directory -Path $installed -Force | Out-Null
foreach ($relative in @($files | ForEach-Object { $_.Path }) + @('package.json')) {
    $destination = Get-PackagePath $installed $relative
    New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
    Copy-Item -LiteralPath (Get-PackagePath $stage $relative) -Destination $destination
}
$sourcePreferences = Join-Path $projectRoot 'target/release/dragon-rust.ini'
Initialize-PackagePreferences $installed $sourcePreferences
if ($CreateDesktopShortcut) {
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($shortcutPath)
    $link.TargetPath = Join-Path $installed 'dragon-rust.exe'
    $link.WorkingDirectory = $installed
    $link.IconLocation = (Join-Path $installed 'dragon.ico') + ',0'
    $link.Arguments = ''
    $link.Description = 'Dragon Pet Rust'
    $link.Save()
    & (Join-Path $PSScriptRoot 'verify-package.ps1') -Directory $installed -Archive $archive -Shortcut $shortcutPath
} else {
    & (Join-Path $PSScriptRoot 'verify-package.ps1') -Directory $installed -Archive $archive
}
Write-Output "Local package: $installed"
Write-Output "ZIP: $archive"
if ($CreateDesktopShortcut) { Write-Output "New shortcut: $shortcutPath" }
