function Get-ExecutableInfo([string]$Path) {
    $bytes = [IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -lt 256 -or [BitConverter]::ToUInt16($bytes,0) -ne 0x5A4D) { throw 'Not a Windows executable' }
    $pe = [BitConverter]::ToInt32($bytes,60)
    if ($pe -lt 0 -or $pe + 256 -gt $bytes.Length -or [BitConverter]::ToUInt32($bytes,$pe) -ne 0x4550) { throw 'Invalid PE header' }
    $optional = $pe + 24
    if ([BitConverter]::ToUInt16($bytes,$optional) -ne 0x20B) { throw 'Expected PE32+ executable' }
    $sectionCount = [BitConverter]::ToUInt16($bytes,$pe+6)
    $sectionTable = $optional + [BitConverter]::ToUInt16($bytes,$pe+20)
    $sections = @(for ($i=0; $i -lt $sectionCount; $i++) {
        $offset = $sectionTable + 40*$i
        [pscustomobject]@{ VirtualSize=[BitConverter]::ToUInt32($bytes,$offset+8);
            Address=[BitConverter]::ToUInt32($bytes,$offset+12);
            RawSize=[BitConverter]::ToUInt32($bytes,$offset+16);
            RawOffset=[BitConverter]::ToUInt32($bytes,$offset+20) }
    })
    function Convert-Rva([uint32]$Rva) {
        foreach ($section in $sections) {
            if ($Rva -ge $section.Address -and $Rva -lt $section.Address + [Math]::Max($section.VirtualSize,$section.RawSize)) {
                return [int]($section.RawOffset + $Rva - $section.Address)
            }
        }
        throw 'Import RVA outside executable sections'
    }
    $imports = @()
    $importRva = [BitConverter]::ToUInt32($bytes,$optional+120)
    if ($importRva -ne 0) {
        $descriptor = Convert-Rva $importRva
        while ([BitConverter]::ToUInt32($bytes,$descriptor+12) -ne 0) {
            $nameAt = Convert-Rva ([BitConverter]::ToUInt32($bytes,$descriptor+12))
            $end = $nameAt
            while ($bytes[$end] -ne 0 -and $end -lt $bytes.Length-1) { $end++ }
            $imports += [Text.Encoding]::ASCII.GetString($bytes,$nameAt,$end-$nameAt)
            $descriptor += 20
        }
    }
    [pscustomobject]@{ Machine=[BitConverter]::ToUInt16($bytes,$pe+4);
        Subsystem=[BitConverter]::ToUInt16($bytes,$optional+68); Imports=@($imports | Sort-Object -Unique) }
}

function Get-PackagePath([string]$Root, [string]$Relative) {
    if ([string]::IsNullOrWhiteSpace($Relative) -or [IO.Path]::IsPathRooted($Relative) -or $Relative.Contains(':')) {
        throw 'Package path must be relative'
    }
    $rootPath = [IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
    $path = [IO.Path]::GetFullPath((Join-Path $rootPath $Relative))
    if (!$path.StartsWith($rootPath,[StringComparison]::OrdinalIgnoreCase)) { throw 'Package path escapes its root' }
    return $path
}

function Assert-PackageFiles([string]$Directory) {
    $manifestPath = Join-Path $Directory 'package.json'
    $manifest = [IO.File]::ReadAllText($manifestPath) | ConvertFrom-Json
    if ($manifest.Product -ne 'Dragon Pet Rust' -or $manifest.Architecture -ne 'windows-x64') { throw 'Wrong package identity' }
    foreach ($file in $manifest.Files) {
        $path = Get-PackagePath $Directory $file.Path
        if (!(Test-Path -LiteralPath $path -PathType Leaf) -or
            (Get-FileHash -LiteralPath $path).Hash -ne $file.SHA256 -or
            (Get-Item -LiteralPath $path).Length -ne $file.Bytes) { throw "Package file mismatch: $($file.Path)" }
    }
    $exe = Get-PackagePath $Directory 'dragon-rust.exe'
    $info = Get-ExecutableInfo $exe
    if ($info.Machine -ne 0x8664 -or $info.Subsystem -ne 2) { throw 'Expected x64 GUI executable without a console' }
    $systemDlls = @('api-ms-win-core-synch-l1-2-0.dll','bcryptprimitives.dll',
        'dwmapi.dll','gdi32.dll','kernel32.dll','ntdll.dll','shell32.dll','user32.dll')
    foreach ($dll in $info.Imports) {
        if ($dll -notin $systemDlls) { throw "Unreviewed executable dependency: $dll" }
    }
    if ($info.Imports.Count -eq 0) { throw 'Executable import inspection found no DLLs' }
    return $manifest
}

function New-PackageArchive([string]$Directory, [string]$Path) {
    # Windows PowerShell's framework ZIP writer uses backslashes; portable
    # archives need explicit forward-slash entry names.
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $output = [IO.File]::Open($Path,[IO.FileMode]::CreateNew)
    $archive = $null
    try {
        $archive = [IO.Compression.ZipArchive]::new($output,[IO.Compression.ZipArchiveMode]::Create,$true)
        foreach ($file in Get-ChildItem -LiteralPath $Directory -File -Recurse | Sort-Object FullName) {
            $relative = $file.FullName.Substring($Directory.Length+1).Replace('\','/')
            $entry = $archive.CreateEntry('Dragon-Pet-Rust/' + $relative,[IO.Compression.CompressionLevel]::Optimal)
            $input = [IO.File]::OpenRead($file.FullName)
            $entryStream = $entry.Open()
            try { $input.CopyTo($entryStream) } finally { $entryStream.Dispose(); $input.Dispose() }
        }
    } finally {
        if ($null -ne $archive) { $archive.Dispose() }
        $output.Dispose()
    }
}

function Initialize-PackagePreferences([string]$Directory, [string]$Source) {
    $destination = Join-Path $Directory 'dragon-rust.ini'
    if (!(Test-Path -LiteralPath $destination) -and (Test-Path -LiteralPath $Source)) {
        [IO.File]::Copy($Source,$destination,$false)
    }
}

function Assert-EnglishQuickStart([string]$Path) {
    if ([IO.File]::ReadAllText($Path) -match '[\u0530-\u058F]') {
        throw 'Public quick-start guide must be English; keep Armenian in private notes and conversation.'
    }
}

function Assert-PublicBinaryPrivacy([string]$Path) {
    $bytes = [IO.File]::ReadAllBytes($Path)
    foreach ($encoding in @([Text.Encoding]::UTF8,[Text.Encoding]::Unicode)) {
        $text = $encoding.GetString($bytes)
        if ($text -match '(?i)([a-z]:[\\/]+users[\\/]+|/(Users|home)/)') {
            throw 'Executable contains personal build paths; rebuild with scripts/verify.ps1 to remap them.'
        }
    }
}
