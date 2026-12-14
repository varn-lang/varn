<#
.SYNOPSIS  Installs a prebuilt Varn release (Windows x86_64).
.EXAMPLE   irm https://raw.githubusercontent.com/varn-lang/varn/main/scripts/install-release.ps1 | iex
.EXAMPLE   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/varn-lang/varn/main/scripts/install-release.ps1))) -Version v0.2.0
#>
param(
    [string]$Version,
    [string]$Dest,
    [switch]$NoPath
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$repo = "varn-lang/varn"
$target = "x86_64-pc-windows-msvc"

if (-not $Dest) {
    $vnHome = if ($env:VN_HOME) { $env:VN_HOME } else { Join-Path $HOME ".vn" }
    $Dest = Join-Path $vnHome "bin"
}

$api = "https://api.github.com/repos/$repo/releases"
$release = if ($Version) { Invoke-RestMethod "$api/tags/$Version" } else { (Invoke-RestMethod $api) | Select-Object -First 1 }
$tag = $release.tag_name
$asset = $release.assets | Where-Object { $_.name -eq "vn-$tag-$target.zip" }
if (-not $asset) { throw "No asset vn-$tag-$target.zip in release $tag" }

$work = Join-Path ([IO.Path]::GetTempPath()) ("varn-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory $work | Out-Null
try {
    $zip = Join-Path $work $asset.name
    Invoke-WebRequest $asset.browser_download_url -OutFile $zip

    $sums = $release.assets | Where-Object { $_.name -eq "SHA256SUMS.txt" }
    if (-not $sums) { throw "Release $tag has no SHA256SUMS.txt; refusing to install an unverified binary" }
    $line = (Invoke-RestMethod $sums.browser_download_url -ErrorAction Stop) -split "`n" | Where-Object { $_ -match [regex]::Escape($asset.name) } | Select-Object -First 1
    if (-not $line) { throw "$($asset.name) is not listed in SHA256SUMS.txt" }
    $expected = ($line.Trim() -split "\s+")[0].ToLower()
    $actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    if ($expected -ne $actual) { throw "Checksum mismatch for $($asset.name): expected $expected, got $actual" }

    $out = Join-Path $work "x"
    Expand-Archive $zip $out
    New-Item -ItemType Directory -Force $Dest | Out-Null
    $stamp = Get-Date -Format "yyyyMMddHHmmssfff"
    Get-ChildItem $out -Recurse -Filter "vn*.exe" | ForEach-Object {
        $dst = Join-Path $Dest $_.Name
        if (Test-Path $dst) { Rename-Item $dst "$($_.Name).old-$stamp" }
        Copy-Item $_.FullName $dst
    }
    Get-ChildItem $Dest -Filter "*.old-*" -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item -Force $_.FullName -ErrorAction SilentlyContinue }
    Write-Host "Installed Varn $tag to $Dest" -ForegroundColor Green
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

if (-not $NoPath) {
    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (($userPath -split ";") -notcontains $Dest) {
        [Environment]::SetEnvironmentVariable("Path", "$userPath;$Dest", "User")
        Write-Host "Added $Dest to your user PATH. Open a new terminal to use 'vn'." -ForegroundColor Yellow
    }
}
