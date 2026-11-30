<#
.SYNOPSIS
  สร้างและติดตั้ง Self-Signed Code Signing Certificate สำหรับใช้ภายในองค์กร (Packing Cam)

.EXAMPLE
  # 1) สร้าง Certificate (.pfx และ .cer) บนเครื่องแอดมิน (สคริปต์จะถามรหัสผ่านแบบซ่อน):
  .\scripts\windows-self-sign.ps1 -Action Generate

  # 2) ติดตั้ง .cer ลงเครื่องสถานีแพ็ก (รัน PowerShell แบบ Run as Administrator):
  .\scripts\windows-self-sign.ps1 -Action Trust -CertPath .\packing-cam-signing.cer
#>

param(
  [Parameter(Mandatory = $true)]
  [ValidateSet('Generate', 'Trust')]
  [string]$Action,

  [string]$Subject = 'CN=Packing Cam Internal, O=Packing Cam Warehouse',
  [string]$OutDir = '.',
  [string]$CertPath = '.\packing-cam-signing.cer',
  [ValidateRange(1, 5)]
  [int]$Years = 2
)

$ErrorActionPreference = 'Stop'

if ($Action -eq 'Generate') {
  $sec = Read-Host -Prompt 'กรอกรหัสผ่านสำหรับไฟล์ .pfx (อย่างน้อย 16 ตัวอักษร แนะนำให้สุ่มจาก password manager)' -AsSecureString
  if ($sec.Length -lt 16) {
    throw 'รหัสผ่าน .pfx ต้องมีความยาวอย่างน้อย 16 ตัวอักษร เพราะไฟล์นี้จะถูกเก็บใน GitHub Secrets'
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
  $b64Path = Join-Path $OutDir 'packing-cam-signing.pfx.b64'

  try {
    $exportArgs = @{ Cert = $cert; FilePath = $pfxPath; Password = $sec }
    # Windows 10 1809+/Server 2019+ can encrypt the PFX with AES-256 instead of the legacy 3DES default.
    if ((Get-Command Export-PfxCertificate).Parameters.ContainsKey('CryptoAlgorithmOption')) {
      $exportArgs['CryptoAlgorithmOption'] = 'AES256_SHA256'
    } else {
      Write-Warning 'Windows รุ่นนี้ไม่รองรับ -CryptoAlgorithmOption ไฟล์ .pfx จะถูกเข้ารหัสแบบเดิม (3DES)'
    }
    Export-PfxCertificate @exportArgs | Out-Null
    Export-Certificate -Cert $cert -FilePath $cerPath | Out-Null

    $b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path $pfxPath)))
    [IO.File]::WriteAllText($b64Path, $b64)
  } finally {
    $storePath = "Cert:\CurrentUser\My\$($cert.Thumbprint)"
    if (Test-Path -LiteralPath $storePath) {
      Remove-Item -LiteralPath $storePath -DeleteKey -Force -ErrorAction SilentlyContinue
    }
  }

  Write-Host ''
  Write-Host 'สร้าง Certificate สำเร็จ (ลบ private key ออกจาก CurrentUser\My แล้ว):' -ForegroundColor Green
  Write-Host "  PFX    (เก็บเป็นความลับ ห้าม commit)         : $pfxPath"
  Write-Host "  PFX B64 (นำเนื้อหาในไฟล์นี้ใส่ GitHub Secrets) : $b64Path"
  Write-Host "  CER    (นำไปติดตั้งบนเครื่องแพ็ก)             : $cerPath"
  Write-Host "  อายุใบรับรอง                                  : $Years ปี (ถึง $($notAfter.ToString('yyyy-MM-dd')))"
  Write-Host ''
  Write-Host 'ขั้นตอนถัดไป: คัดลอกค่าในไฟล์ .pfx.b64 ไปใส่ GitHub Secrets -> WINDOWS_SIGN_PFX_BASE64 และลบทิ้งเมื่อใส่เสร็จ' -ForegroundColor Yellow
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
