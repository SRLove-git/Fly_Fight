# Run from the repository root. Each replay uses a new output path.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$work = Join-Path 'target' ([guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work -Force | Out-Null
$flags = @('-std=c99', '-Wall', '-Wextra', '-Werror', '-Wconversion', '-pedantic', '-O2')
gcc @flags firmware/tc/ff_tc.c firmware/tc/test_ff_tc.c -o "$work/test_ff_tc.exe"
if ($LASTEXITCODE) { throw 'Failed to compile TC test' }
& "$work/test_ff_tc.exe"
if ($LASTEXITCODE) { throw 'TC test failed' }
gcc @flags firmware/tc/ff_tc.c tests/check_stream.c -o "$work/check_stream.exe"
if ($LASTEXITCODE) { throw 'Failed to compile stream test' }
foreach ($speed in 10, 6) {
    $expected = if ($speed -eq 10) { 2 } else { 0 }
    $file = "$work/replay-$speed.bin"
    cargo run --locked --example replay -- tracks/round_trip.json $file $speed
    if ($LASTEXITCODE) { throw 'Replay failed' }
    & "$work/check_stream.exe" $file $expected
    if ($LASTEXITCODE) { throw 'Stream test failed' }
}
