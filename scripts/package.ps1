# Build and smoke-test the Windows x64 distribution from the repository root.
# Only stage project files listed by git. Never collect files from a live log directory.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

if (!(Test-Path -LiteralPath 'Cargo.toml')) { throw 'Run in the repository root' }
$metadata = cargo metadata --format-version 1 --locked --no-deps | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'Cannot load Cargo metadata' }
$version = ($metadata.packages | Where-Object name -eq 'fly-fight').version
if ($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Expected a stable package version' }
$pkg = "Fly-Fight-v$version-windows-x64"
$target = $metadata.target_directory
$stage = Join-Path $target ([guid]::NewGuid().ToString('N'))
$dir = Join-Path $stage $pkg
$zip = Join-Path $target "$pkg.zip"
New-Item -ItemType Directory -Path "$dir/samples" -Force | Out-Null

cargo build --locked --release --bin fly-fight --example replay --example capture
if ($LASTEXITCODE) { throw 'Release build failed' }
Copy-Item -LiteralPath "$target/release/fly-fight.exe","$target/release/examples/replay.exe","$target/release/examples/capture.exe" -Destination $dir
$flags = @('-std=c11', '-Wall', '-Wextra', '-Wconversion', '-pedantic', '-Werror', '-O2', '-static', '-s')
gcc @flags firmware/tc/ff_tc.c firmware/tc/ff_feedback.c examples/board_reply.c -o "$dir/board_reply.exe"
if ($LASTEXITCODE) { throw 'Synthetic board build failed' }

# Keep relative links and include the Rust and TC sources for offline reference.
$files = git ls-files -- README.md CONTRIBUTING.md CHANGELOG.md Cargo.toml Cargo.lock docs src scripts firmware tests examples tracks templates models samples/camera
if ($LASTEXITCODE) { throw 'Cannot list versioned source files' }
foreach ($file in $files) {
    $dest = Join-Path $dir $file
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dest) | Out-Null
    Copy-Item -LiteralPath $file -Destination $dest
}
foreach ($speed in 6,10) {
    & "$dir/replay.exe" "$dir/tracks/round_trip.json" "$dir/samples/replay-$speed.bin" $speed
    if ($LASTEXITCODE) { throw 'Cannot generate TC input' }
    & "$dir/replay.exe" "$dir/tracks/competition.json" "$dir/samples/competition-$speed.bin" $speed
    if ($LASTEXITCODE) { throw 'Cannot generate competition input' }
}
foreach ($mode in 'field','bench') {
    $name = if ($mode -eq 'field') { 'demo' } else { 'bench' }
    & "$dir/board_reply.exe" "$dir/samples/replay-10.bin" "$dir/samples/$name.bin" "$dir/samples/$name.txt" $mode
    if ($LASTEXITCODE) { throw 'Cannot generate TC feedback' }
}
if ((Get-FileHash "$dir/samples/demo.bin").Hash -ne (Get-FileHash 'samples/demo.bin').Hash) {
    throw 'Release output and embedded demo differ'
}
foreach ($exe in 'fly-fight.exe','replay.exe','board_reply.exe','capture.exe') {
    $pe = [IO.File]::ReadAllBytes((Join-Path $dir $exe))
    $offset = [BitConverter]::ToInt32($pe, 60)
    if ([BitConverter]::ToUInt16($pe, $offset + 4) -ne 0x8664) { throw "$exe is not x64" }
}

Compress-Archive -LiteralPath $dir -DestinationPath $zip -CompressionLevel Optimal -Force
$verify = Join-Path $stage 'verify'
Expand-Archive -LiteralPath $zip -DestinationPath $verify
Push-Location (Join-Path $verify $pkg)
try {
    foreach ($file in $files) {
        if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing $file" }
    }
    .\capture.exe --help
    if ($LASTEXITCODE) { throw 'Offline camera CLI failed' }
    gcc @flags -Isamples/camera examples/camera_probe.c -o "$stage/camera_probe.exe"
    if ($LASTEXITCODE) { throw 'C camera fixture failed to compile' }
    & "$stage/camera_probe.exe" samples/camera/frame_000000_8320ms.raw
    if ($LASTEXITCODE) { throw 'Camera array and RAW sample differ' }
    .\replay.exe tracks/detour.json "$stage/detour.csv" 10 templates/telemetry.txt
    if ($LASTEXITCODE) { throw 'Offline TX failed' }
    .\board_reply.exe samples/replay-10.bin "$stage/check.bin" "$stage/check.txt" field
    if ($LASTEXITCODE) { throw 'Offline RX failed' }
    foreach ($format in 'bin','txt') {
        if ((Get-FileHash "$stage/check.$format").Hash -ne (Get-FileHash "samples/demo.$format").Hash) {
            throw "Extracted $format sample mismatch"
        }
    }
} finally {
    Pop-Location
}
Get-FileHash -Algorithm SHA256 -LiteralPath $zip
