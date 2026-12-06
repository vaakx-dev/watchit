$ErrorActionPreference = "Stop"

$here = $PSScriptRoot
$dll = Join-Path $here "libmpv-2.dll"
if (Test-Path $dll) { exit 0 }

function Get-LatestAsset {
    $headers = @{ "User-Agent" = "watchit" }
    if ($env:GITHUB_TOKEN) {
        $headers["Authorization"] = "Bearer $env:GITHUB_TOKEN"
    }
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/zhongfly/mpv-winbuild/releases/latest" -Headers $headers
    $asset = $release.assets | Where-Object { $_.name -match '^mpv-dev-x86_64-\d{8}-git-[0-9a-f]+\.7z$' } | Select-Object -First 1
    if (-not $asset) { throw "no x86_64 libmpv asset found in release $($release.tag_name)" }
    return $asset
}

function Assert-AssetDigest($path, $asset) {
    if ($asset.digest -notmatch '^sha256:([0-9a-f]{64})$') {
        throw "missing sha256 digest for $($asset.name)"
    }
    $expected = $Matches[1]
    $actual = (Get-FileHash $path -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $expected) {
        throw "checksum mismatch for $($asset.name): expected $expected, got $actual"
    }
}

$asset = Get-LatestAsset
$archive = Join-Path ([System.IO.Path]::GetTempPath()) $asset.name
try {
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $archive
    Assert-AssetDigest $archive $asset
    7z x $archive "-o$here" -y libmpv-2.dll | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "7z failed with exit code $LASTEXITCODE" }
    if (-not (Test-Path $dll)) { throw "libmpv-2.dll not found in $($asset.name)" }
} finally {
    if (Test-Path $archive) { Remove-Item -Force $archive }
}
