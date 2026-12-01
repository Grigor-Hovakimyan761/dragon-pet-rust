param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'package-support.ps1')
$Directory = (Resolve-Path -LiteralPath $Directory).Path
$null = Assert-PackageFiles $Directory
foreach ($relative in @('../Settings/x.ini','C:\Windows\x','file:stream')) {
    $rejected = $false
    try { Get-PackagePath $Directory $relative | Out-Null } catch { $rejected = $true }
    if (!$rejected) { throw 'Escaping package path accepted' }
}
$projectRoot = Split-Path -Parent $PSScriptRoot
$fixture = Join-Path $projectRoot ('verification/package-test-' + [Guid]::NewGuid().ToString('N'))
Copy-Item -LiteralPath $Directory -Destination $fixture -Recurse
foreach ($encoding in @([Text.Encoding]::UTF8,[Text.Encoding]::Unicode)) {
    $privateFixture = Join-Path $fixture 'private-path-fixture.bin'
    $examplePath = 'C:' + [char]92 + 'Users' + [char]92 + 'example' + [char]92 + 'project'
    [IO.File]::WriteAllBytes($privateFixture,$encoding.GetBytes($examplePath))
    $rejected = $false
    try { Assert-PublicBinaryPrivacy $privateFixture } catch { $rejected = $true }
    if (!$rejected) { throw 'Private build path accepted in a published binary' }
}
Assert-PublicBinaryPrivacy (Join-Path $Directory 'dragon-rust.exe')
$guide = Join-Path $fixture 'START-HERE.txt'
Assert-EnglishQuickStart $guide
[IO.File]::AppendAllText($guide,[string][char]0x0531)
$rejected = $false
try { Assert-EnglishQuickStart $guide } catch { $rejected = $true }
if (!$rejected) { throw 'Private-language guide was accepted for a public package' }
Copy-Item -LiteralPath (Join-Path $Directory 'START-HERE.txt') -Destination $guide
$license = Join-Path $fixture 'LICENSE'
[IO.File]::AppendAllText($license,'tampered')
$rejected = $false
try { Assert-PackageFiles $fixture | Out-Null } catch { $rejected = $true }
if (!$rejected) { throw 'Corrupted package accepted' }
Copy-Item -LiteralPath (Join-Path $Directory 'LICENSE') -Destination $license
$null = Assert-PackageFiles $fixture
Remove-Item -LiteralPath (Join-Path $fixture 'LICENSE-Fidget')
$rejected = $false
try { Assert-PackageFiles $fixture | Out-Null } catch { $rejected = $true }
if (!$rejected) { throw 'Missing license accepted' }
Copy-Item -LiteralPath (Join-Path $Directory 'LICENSE-Fidget') -Destination (Join-Path $fixture 'LICENSE-Fidget')
[IO.File]::WriteAllText((Join-Path $fixture 'dragon-rust.ini'),"size=320`nroam=false`n")
$chosenHash = (Get-FileHash -LiteralPath (Join-Path $fixture 'dragon-rust.ini')).Hash
$sourcePreferences = Join-Path $fixture 'test-source.ini'
[IO.File]::WriteAllText($sourcePreferences,"size=190`nroam=true`n")
Initialize-PackagePreferences $fixture $sourcePreferences
if ((Get-FileHash -LiteralPath (Join-Path $fixture 'dragon-rust.ini')).Hash -ne $chosenHash) {
    throw 'An existing distinct local preference was overwritten'
}
$fresh = Join-Path $fixture 'fresh-settings'
New-Item -ItemType Directory -Path $fresh | Out-Null
Initialize-PackagePreferences $fresh $sourcePreferences
if ((Get-FileHash -LiteralPath (Join-Path $fresh 'dragon-rust.ini')).Hash -ne (Get-FileHash -LiteralPath $sourcePreferences).Hash) {
    throw 'First local package did not inherit preferences'
}
$uncleanZip = Join-Path (Split-Path -Parent $fixture) ((Split-Path -Leaf $fixture) + '.zip')
New-PackageArchive $fixture $uncleanZip
$rejected = $false
try { & (Join-Path $PSScriptRoot 'verify-package.ps1') -Directory $Directory -Archive $uncleanZip | Out-Null }
catch { $rejected = $true }
if (!$rejected) { throw 'ZIP with personal preferences accepted' }
[ordered]@{ Checks=@('valid package','path confinement','tampered file rejected','missing license rejected',
        'first settings inherited','distinct existing settings preserved','ZIP with preferences rejected',
        'private-language quick-start rejected','private binary paths rejected in UTF8 and UTF16');
    GuiLaunched=$false; Fixture=$fixture } | ConvertTo-Json -Depth 3 |
    Set-Content -LiteralPath (Join-Path $projectRoot 'verification/package-tests.json') -Encoding UTF8
Write-Output 'PASS: actual package integrity and negative corruption/missing-license/settings-in-ZIP checks; no GUI launched.'
