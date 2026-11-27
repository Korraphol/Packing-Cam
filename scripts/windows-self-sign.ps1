<#
.SYNOPSIS
  สร้างและติดตั้ง Self-Signed Code Signing Certificate สำหรับใช้ภายในองค์กร (Packing Cam)

.EXAMPLE
  # 1) สร้าง Certificate (.pfx และ .cer) บนเครื่องแอดมิน:
  .\scripts\windows-self-sign.ps1 -Action Generate -Password "ตั้งรหัสผ่านที่ปลอดภัย"

  # 2) ติดตั้ง .cer ลงเครื่องสถานีแพ็ก (รัน PowerShell แบบ Run as Administrator):
  .\scripts\windows-self-sign.ps1 -Action Trust -CertPath .\packing-cam-signing.cer
#>

param(
  [Parameter(Mandatory = $true)]
  [ValidateSet('Generate', 'Trust')]
  [string]$Action,

  [string]$Subject = 'CN=Packing Cam Internal, O=Packing Cam Warehouse',
  [string]$OutDir = '.',
  [string]$Password = '',
  [string]$CertPath = '.\packing-cam-signing.cer',
  [int]$Years = 5
)

$ErrorActionPreference = 'Stop'

if ($Action -eq 'Generate') {
  if ([string]::IsNullOrWhiteSpace($Password)) {
    $sec = Read-Host -Prompt 'กรอกรหัสผ่านสำหรับไฟล์ .pfx' -AsSecureString
  } else {
    $sec = ConvertTo-SecureString -String $Password -AsPlainText -Force
  }

  $notAfter = (Get-Date).AddYears($Years)
  $cert = New-SelfSignedCertificate `
    -Type CodeSigningCert `
    -Subject $Subject `
    -KeyAlgorithm RSA `
    -KeyLength 2048 `
    -HashAlgorithm SHA256 `
    -CertStoreLocation 'Cert:\CurrentUser\My' `
    -NotAfter $notAfter

  New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
  $pfxPath = Join-Path $OutDir 'packing-cam-signing.pfx'
  $cerPath = Join-Path $OutDir 'packing-cam-signing.cer'

  Export-PfxCertificate -Cert $cert -FilePath $pfxPath -Password $sec | Out-Null
  Export-Certificate -Cert $cert -FilePath $cerPath | Out-Null

  $b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path $pfxPath)))

  Write-Host ''
  Write-Host 'สร้าง Certificate สำเร็จ:' -ForegroundColor Green
  Write-Host "  PFX (เก็บเป็นความลับ ห้าม commit): $pfxPath"
  Write-Host "  CER (นำไปติดตั้งบนเครื่องแพ็ก)   : $cerPath"
  Write-Host ''
  Write-Host 'ค่าสำหรับใส่ใน GitHub Secrets -> WINDOWS_SIGN_PFX_BASE64:' -ForegroundColor Cyan
  Write-Host $b64
  Write-Host ''
  Write-Host 'อย่าลืมใส่ WINDOWS_SIGN_PFX_PASSWORD ใน GitHub Secrets ด้วยรหัสผ่านที่ตั้งไว้' -ForegroundColor Yellow
  exit 0
}

if ($Action -eq 'Trust') {
  if (-not (Test-Path -LiteralPath $CertPath)) {
    throw "ไม่พบไฟล์ certificate: $CertPath"
  }

  $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
  if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'กรุณาเปิด PowerShell แบบ Run as Administrator ก่อนติดตั้ง certificate'
  }

  Import-Certificate -FilePath $CertPath -CertStoreLocation 'Cert:\LocalMachine\Root' | Out-Null
  Import-Certificate -FilePath $CertPath -CertStoreLocation 'Cert:\LocalMachine\TrustedPublisher' | Out-Null

  Write-Host "ติดตั้ง $CertPath ลง Trusted Root และ Trusted Publishers เรียบร้อยแล้ว" -ForegroundColor Green
}
