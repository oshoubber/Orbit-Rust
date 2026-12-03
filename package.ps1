param([string]$Destination = (Join-Path $PSScriptRoot 'dist'))
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
. "$PSScriptRoot/release-paths.ps1"
try {
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed.' }
    $metadata = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc --locked --offline | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not locate the converter scripts.' }
    $core = $metadata.packages | Where-Object { $_.name -eq 'converter-core' } | Select-Object -First 1
    $root = Split-Path $core.manifest_path
    $release = $Destination
    New-Item -ItemType Directory -Path $release -Force | Out-Null
    # Windows Essentials is a static build; Orbit only needs the transcoder.
    $version = '9.1'
    $name = "ffmpeg-${version}-essentials_build"
    $url = "https://github.com/GyanD/codexffmpeg/releases/download/$version/$name.zip"
    $digest = 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd'
    $archive = Join-Path $metadata.target_directory "$name.zip"
    if (!(Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive).Hash -ne $digest) {
        $download = "$archive.$PID.part"
        try {
            Invoke-WebRequest -Uri $url -OutFile $download
            if ((Get-FileHash -LiteralPath $download).Hash -ne $digest) { throw 'FFmpeg release checksum mismatch.' }
            Move-Item -LiteralPath $download -Destination $archive -Force
        } finally { if (Test-Path -LiteralPath $download) { Remove-Item -LiteralPath $download } }
    }
    $engine = New-Item -ItemType Directory -Path (Join-Path $release 'engines/ffmpeg') -Force
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        foreach ($entry in 'bin/ffmpeg.exe','LICENSE','README.txt') {
            $file = $zip.GetEntry("$name/$entry")
            if (!$file) { throw "Missing FFmpeg archive entry: $entry" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($file, (Join-Path $engine.FullName $file.Name), $true)
        }
    } finally { $zip.Dispose() }
    Set-Content -LiteralPath (Join-Path $engine.FullName 'SOURCE.txt') -Value @(
        "Windows build: $url", "SHA-256 (archive): $digest",
        "FFmpeg source: https://github.com/FFmpeg/FFmpeg/tree/n$version",
        'Build information and dependencies: https://www.gyan.dev/ffmpeg/builds/'
    )
    Copy-Item -LiteralPath (Join-Path $metadata.target_directory 'release\orbit.exe') -Destination (Join-Path $release 'Orbit.exe') -Force
    $scripts = Join-Path $root 'scripts'
    foreach ($script in Get-ChildItem -LiteralPath $scripts -Filter '*.py' -File -Recurse) {
        $relative = $script.FullName.Substring($scripts.Length + 1)
        $output = Join-Path (Join-Path $release 'scripts') $relative
        New-Item -ItemType Directory -Path (Split-Path $output) -Force | Out-Null
        Copy-Item -LiteralPath $script.FullName -Destination $output -Force
    }
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $release 'converter-core-LICENSE.txt') -Force
    Copy-Item -LiteralPath 'assets\React-Bits-LICENSE.md' -Destination $release -Force
} finally { $env:CARGO_ENCODED_RUSTFLAGS = $previousRustFlags; Pop-Location }
