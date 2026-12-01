# Run package.ps1 first to populate dist with the app and its runtime files.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo build --release --locked -p orbit-portable
    if ($LASTEXITCODE -ne 0) { throw 'Portable launcher build failed.' }
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the launcher.' }
    $stage = New-Item -ItemType Directory -Path (Join-Path $metadata.target_directory ([guid]::NewGuid().ToString()))
    try {
        $items = 'Orbit.exe','engines','scripts','converter-core-LICENSE.txt','React-Bits-LICENSE.md'
        $payload = $items | ForEach-Object { (Get-Item -LiteralPath (Join-Path 'dist' $_)).FullName }
        $zip = Join-Path $stage.FullName 'Orbit-Windows-x64.zip'
        Compress-Archive -LiteralPath $payload -DestinationPath $zip -CompressionLevel Optimal
        $exe = Join-Path $stage.FullName 'Orbit-Portable-x64.exe'
        Copy-Item -LiteralPath (Join-Path $metadata.target_directory 'release/orbit-portable.exe') -Destination $exe
        $output = [IO.File]::Open($exe, [IO.FileMode]::Append)
        try {
            $inputZip = [IO.File]::OpenRead($zip)
            try { $inputZip.CopyTo($output) } finally { $inputZip.Dispose() }
        } finally { $output.Dispose() }
        Move-Item -LiteralPath $zip,$exe -Destination 'dist' -Force
    } finally {
        # Only files created by this invocation can be left here on a failed build.
        foreach ($name in 'Orbit-Windows-x64.zip','Orbit-Portable-x64.exe') {
            $file = Join-Path $stage.FullName $name
            if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
        }
        [IO.Directory]::Delete($stage.FullName)
    }
} finally { Pop-Location }
