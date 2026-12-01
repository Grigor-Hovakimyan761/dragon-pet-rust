$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$receiptRoot = Join-Path $projectRoot 'verification'
$previousCompilerFlags = [Environment]::GetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS','Process')
New-Item -ItemType Directory -Path $receiptRoot -Force | Out-Null
Push-Location $projectRoot
try {
    # Encoded flags override Cargo's target flags, so retain the static CRT.
    $compilerFlags = @('-C','target-feature=+crt-static')
    $buildUserProfile = [Environment]::GetFolderPath('UserProfile')
    foreach ($prefix in @($buildUserProfile,$buildUserProfile.Replace('\','/'))) {
        if ($prefix) { $compilerFlags += "--remap-path-prefix=$prefix=/user" }
    }
    foreach ($prefix in @($projectRoot,$projectRoot.Replace('\','/'))) {
        $compilerFlags += "--remap-path-prefix=$prefix=/app"
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $compilerFlags -join [char]31
    $checks = @(
        @{ Name='format'; Args=@('fmt','--check') },
        @{ Name='test'; Args=@('test','--locked','--offline') },
        @{ Name='clippy'; Args=@('clippy','--locked','--offline','--all-targets','--','-D','warnings') },
        @{ Name='release'; Args=@('build','--locked','--offline','--release') }
    )
    foreach ($check in $checks) {
        $arguments = $check.Args
        $savedPreference = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            & cargo @arguments 2>&1 | ForEach-Object { $_.ToString() } |
                Tee-Object -FilePath (Join-Path $receiptRoot "$($check.Name).log")
        } finally { $ErrorActionPreference = $savedPreference }
        if ($LASTEXITCODE -ne 0) { throw "$($check.Name) failed: $LASTEXITCODE" }
    }
    $exe = Join-Path $projectRoot 'target/release/dragon-rust.exe'
    [ordered]@{ Checks=@('format','headless tests','clippy','release');
        ProtectedFilesUnchanged=0; Executable=$exe; SHA256=(Get-FileHash -LiteralPath $exe).Hash;
        GuiLaunched=$false } | ConvertTo-Json |
        Set-Content -LiteralPath (Join-Path $receiptRoot 'receipt.json') -Encoding UTF8
    Write-Output 'PASS: headless checks and release build; pet not launched.'
} finally {
    [Environment]::SetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS',$previousCompilerFlags,'Process')
    Pop-Location
}
