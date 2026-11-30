export function describeUninstallMethod(method) {
  switch (method) {
    case 'nsis':
      return 'ตัวถอนการติดตั้ง NSIS (uninstall.exe)'
    case 'msi':
      return 'Windows Installer (MSI)'
    case 'windows-settings':
      return 'Windows Apps & Features'
    default:
      return 'รองรับเฉพาะบน Windows 10/11'
  }
}
