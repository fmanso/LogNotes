# Package the Windows build: the executable, the Qt libraries and plugins it needs, and the licence.
#
# Run by the `windows` job in .github/workflows/ci.yml, after `cargo build --release`. Not usable from the
# Linux side: windeployqt ships with the Windows Qt.

$ErrorActionPreference = "Stop"

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$stage = "dist/stage/LogNotes-$version"

Remove-Item -Recurse -Force dist -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item target/release/lognotes-qt.exe "$stage/LogNotes.exe"
Copy-Item target/release/lognotes-mcp.exe "$stage/lognotes-mcp.exe"
Copy-Item packaging/lognotes.svg, README.md, LICENSE $stage/
Copy-Item -Recurse lognotes-qt/web/dist "$stage/web"

# Everything the executable loads at runtime: Qt DLLs, the QML modules, the platform and image plugins.
# windeployqt only learns the QML imports from the sources: the app's QML lives in the executable's qrc.
# --no-translations keeps the app English-only; windeployqt still copies the one locale WebEngine
# hard-requires (en-US) beside the Qt translations it skips.
windeployqt --release --no-translations --no-system-d3d-compiler --no-opengl-sw `
  --qmldir lognotes-qt/qml "$stage/LogNotes.exe"

# The board's Chromium: the multi-process helper, the resource files, ICU, and the en-US fallback that
# --no-translations still leaves WebEngine. windeployqt warns — and succeeds — when its Qt install has
# no WebEngine locales at all, so a zip that cannot open a board would build green; the package names
# what a board needs and fails without it, instead of failing on the first Windows machine that tries.
if (-not (Test-Path "$stage/qml/QtWebEngine/qtwebenginequickplugin.dll")) {
  throw "QtWebEngine QML plugin missing from the package"
}
if (-not (Test-Path "$stage/QtWebEngineProcess.exe")) {
  throw "QtWebEngineProcess missing from the package"
}
$webEngineResources = "icudtl.dat", "qtwebengine_resources.pak", `
                      "qtwebengine_resources_100p.pak", "qtwebengine_resources_200p.pak"
foreach ($resource in $webEngineResources) {
  if (-not (Test-Path "$stage/resources/$resource")) {
    throw "QtWebEngine resource missing from the package: $resource"
  }
}
if (-not (Test-Path "$stage/translations/qtwebengine_locales/en-US.pak")) {
  throw "QtWebEngine en-US locale fallback missing from the package"
}

# The board's bridge: the canvas talks to the app through QtWebChannel — the block map, document
# saves, block opens, and the theme all cross it — so the two DLLs the app links and the QML plugin
# must ride in the zip, and their absence is a packaging failure, not a runtime surprise.
$webChannelFiles = "Qt6WebChannel.dll", "Qt6WebChannelQuick.dll", `
                   "qml/QtWebChannel/webchannelquickplugin.dll"
foreach ($file in $webChannelFiles) {
  if (-not (Test-Path "$stage/$file")) {
    throw "QtWebChannel file missing from the package: $file"
  }
}

$zip = "dist/LogNotes-$version-windows-x86_64.zip"
Compress-Archive -Path "$stage/*" -DestinationPath $zip
Write-Host "wrote $zip"
