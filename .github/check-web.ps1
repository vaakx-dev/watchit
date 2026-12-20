$ErrorActionPreference = 'Stop'
$desktop = Get-Content -Raw desktop/tauri.conf.json | ConvertFrom-Json
cmd /c $desktop.build.beforeBuildCommand
if ($LASTEXITCODE) { exit $LASTEXITCODE }

cargo build --locked --release --bin watchit-server
if ($LASTEXITCODE) { exit $LASTEXITCODE }

node server/app/tests/web-upgrade.mjs target/release/watchit-server.exe web/dist
exit $LASTEXITCODE
