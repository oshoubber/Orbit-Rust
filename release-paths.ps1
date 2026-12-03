# Cargo accepts one argument per unit separator, including paths containing spaces.
$previousRustFlags = $env:CARGO_ENCODED_RUSTFLAGS
$separator = [char]31
$flags = @()
if ($previousRustFlags) { $flags += $previousRustFlags.Split($separator) }
elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split '\s+' }
$flags += "--remap-path-prefix=$env:USERPROFILE=/builder"
$flags += "--remap-path-prefix=$PSScriptRoot=/orbit"
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join $separator
