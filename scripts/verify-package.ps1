param(
    [Parameter(Mandatory=$true)][string]$Directory,
    [string]$Archive,
    [string]$Shortcut
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'package-support.ps1')
$Directory = (Resolve-Path -LiteralPath $Directory).Path
$manifest = Assert-PackageFiles $Directory
Assert-EnglishQuickStart (Join-Path $Directory 'START-HERE.txt')
Assert-PublicBinaryPrivacy (Join-Path $Directory 'dragon-rust.exe')
$reference = Join-Path (Split-Path -Parent $PSScriptRoot) 'target/release/dragon-rust.exe'
if ((Get-FileHash -LiteralPath $reference).Hash -ne (Get-FileHash -LiteralPath (Join-Path $Directory 'dragon-rust.exe')).Hash) {
    throw 'Packaged executable differs from the verified release'
}
if ($Archive) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Archive).Path)
    try {
        $expected = @($manifest.Files | ForEach-Object { $_.Path }) + @('package.json')
        $entries = @($zip.Entries | Where-Object { !$_.FullName.EndsWith('/') })
        if ($entries.Count -ne $expected.Count) { throw 'Unexpected ZIP contents' }
        foreach ($relative in $expected) {
            $entryName = 'Dragon-Pet-Rust/' + $relative.Replace('\','/')
            $entry = $zip.GetEntry($entryName)
            if ($null -eq $entry) { throw "Missing ZIP entry: $entryName" }
            $stream = $entry.Open()
            $hasher = [Security.Cryptography.SHA256]::Create()
            try { $hash = [BitConverter]::ToString($hasher.ComputeHash($stream)).Replace('-','') }
            finally { $hasher.Dispose(); $stream.Dispose() }
            if ($hash -ne (Get-FileHash -LiteralPath (Get-PackagePath $Directory $relative)).Hash) {
                throw "ZIP file mismatch: $relative"
            }
        }
        if ($entries.FullName -match '(?i)(\.ini$|\.log$|\.lnk$|\.ps1$)') { throw 'ZIP contains local settings/logs or machine-specific launchers' }
    } finally { $zip.Dispose() }
}
if ($Shortcut) {
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut((Resolve-Path -LiteralPath $Shortcut).Path)
    if ($link.TargetPath -ne (Join-Path $Directory 'dragon-rust.exe') -or
        $link.WorkingDirectory -ne $Directory -or $link.Arguments -ne '' -or
        $link.IconLocation -ne ((Join-Path $Directory 'dragon.ico') + ',0')) { throw 'Shortcut target, directory, arguments or icon mismatch' }
}
$info = Get-ExecutableInfo (Join-Path $Directory 'dragon-rust.exe')
[pscustomobject]@{ Package=$Directory; Files=$manifest.Files.Count; ExeSHA256=(Get-FileHash -LiteralPath (Join-Path $Directory 'dragon-rust.exe')).Hash;
    Imports=$info.Imports; ArchiveChecked=[bool]$Archive; ShortcutChecked=[bool]$Shortcut; GuiLaunched=$false } | ConvertTo-Json -Depth 3
