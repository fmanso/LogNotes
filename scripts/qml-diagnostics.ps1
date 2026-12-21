param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Mode,
    [Parameter(Position = 1)]
    [string]$CargoBin = "",
    [Parameter(Position = 2)]
    [string]$QtDir = ""
)

# Run a driven scenario offscreen on Windows with a throwaway TEMP/TMP, the native counterpart to
# the POSIX recipe's mktemp/trap/TMPDIR. It opens no visible window; the diagnostics check reads the
# Qt message handler in-process through lognotes-qt/src/livetest.rs.
$ErrorActionPreference = "Stop"

if ($CargoBin) {
    $env:PATH = "$CargoBin;$env:PATH"
}
if ($QtDir) {
    $env:PATH = "$(Join-Path $QtDir 'bin');$env:PATH"
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("lognotes-qml-diagnostics-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmp | Out-Null

try {
    $env:QT_QPA_PLATFORM = "offscreen"
    $env:QSG_RENDER_LOOP = "basic"
    $env:TEMP = $tmp
    $env:TMP = $tmp
    $env:TMPDIR = $tmp
    & cargo run -p lognotes-qt --features driver -- $Mode
    $code = if ($null -eq $LASTEXITCODE) { 1 } else { $LASTEXITCODE }
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}

exit $code
