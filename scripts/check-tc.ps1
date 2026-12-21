# Run from the repository root. Each replay uses a new output path.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$work = Join-Path 'target' ([guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work -Force | Out-Null
$flags = @('-std=c99', '-Wall', '-Wextra', '-Werror', '-Wconversion', '-pedantic', '-O2')
gcc @flags -Isamples/camera examples/camera_probe.c -o "$work/camera_probe.exe"
if ($LASTEXITCODE) { throw 'Failed to compile the C camera fixture' }
& "$work/camera_probe.exe" samples/camera/frame_000000_8320ms.raw
if ($LASTEXITCODE) { throw 'RAW image and C camera array differ' }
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
    & "$work/check_stream.exe" $file $expected 17
    if ($LASTEXITCODE) { throw 'Round-trip stream test failed' }
    $race = "$work/competition-$speed.bin"
    cargo run --locked --example replay -- tracks/competition.json $race $speed
    if ($LASTEXITCODE) { throw 'Competition replay failed' }
    & "$work/check_stream.exe" $race $expected 18
    if ($LASTEXITCODE) { throw 'Stream test failed' }
}
gcc @flags firmware/tc/ff_tc.c firmware/tc/ff_feedback.c tests/test_feedback.c -o "$work/test_feedback.exe"
if ($LASTEXITCODE) { throw 'Failed to compile feedback test' }
& "$work/test_feedback.exe"
if ($LASTEXITCODE) { throw 'Feedback test failed' }
gcc @flags firmware/tc/ff_tc.c firmware/tc/ff_feedback.c examples/board_reply.c -o "$work/board_reply.exe"
if ($LASTEXITCODE) { throw 'Failed to build the synthetic board' }
foreach ($mode in 'bench', 'field') {
    & "$work/board_reply.exe" "$work/replay-10.bin" "$work/$mode.bin" "$work/$mode.txt" $mode
    if ($LASTEXITCODE) { throw 'Board reply failed' }
}
$previousDir = $env:FF_RX_TEST_DIR
try {
    $env:FF_RX_TEST_DIR = $work
    cargo test --locked --test feedback check_c_output -- --ignored
    if ($LASTEXITCODE) { throw 'Rust/C feedback interoperability failed' }
} finally {
    $env:FF_RX_TEST_DIR = $previousDir
}
