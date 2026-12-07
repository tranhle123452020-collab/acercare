<#
    build.ps1 - Tao bo cai dat mot file: AcerCareSetup.exe

    Thu tu bat buoc (setup nhung san app ben trong):
      1. Build app        -> target\release\AcerCare.exe
      2. Copy vao payload -> crates\acercare-setup\payload\AcerCare.exe
      3. Build setup      -> target\release\AcerCareSetup.exe

    Chay:  powershell -ExecutionPolicy Bypass -File .\build.ps1
#>

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
Set-Location $root

$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }

function Step($n, $text) {
    Write-Host ""
    Write-Host "== $n. $text" -ForegroundColor Cyan
}

Step 1 "Build ung dung (AcerCare.exe)"
& $cargo build --release -p acerbat-gui
if ($LASTEXITCODE -ne 0) { throw "build app that bai" }

$app = Join-Path $root 'target\release\AcerCare.exe'
if (-not (Test-Path $app)) { throw "khong thay $app" }
Write-Host ("   " + [math]::Round((Get-Item $app).Length/1MB,2) + " MB")

Step 2 "Nhung vao bo cai dat"
$payloadDir = Join-Path $root 'crates\acercare-setup\payload'
New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null
Copy-Item $app (Join-Path $payloadDir 'AcerCare.exe') -Force
Write-Host "   payload san sang"

Step 3 "Build bo cai dat (AcerCareSetup.exe)"
& $cargo build --release -p acercare-setup
if ($LASTEXITCODE -ne 0) { throw "build setup that bai" }

$setup = Join-Path $root 'target\release\AcerCareSetup.exe'
Write-Host ""
Write-Host "XONG" -ForegroundColor Green
Write-Host ("  App   : " + $app)
Write-Host ("  Setup : " + $setup + "  (" + [math]::Round((Get-Item $setup).Length/1MB,2) + " MB)")
Write-Host ""
Write-Host "Gui file AcerCareSetup.exe cho nguoi khac - mot file duy nhat." -ForegroundColor Yellow
