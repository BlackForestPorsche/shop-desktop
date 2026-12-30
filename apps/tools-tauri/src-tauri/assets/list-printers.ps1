$ErrorActionPreference = 'Stop'
$rows = @(Get-CimInstance Win32_Printer | ForEach-Object {
  [pscustomobject]@{
    Name = $_.Name
    PortName = $_.PortName
    DriverName = $_.DriverName
    PrinterStatus = [int]$_.PrinterStatus
    WorkOffline = [bool]$_.WorkOffline
    Default = [bool]$_.Default
  }
})
ConvertTo-Json -InputObject $rows -Compress
