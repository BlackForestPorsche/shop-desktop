# Remove Black Forest Tools from this Windows user (shortcuts, autostart, update task).
# Keeps %LOCALAPPDATA%\blackforest-tools (session / widget login) unless -WipeSession.
# Keeps %USERPROFILE%\shop-desktop unless -RemoveFiles.
#
#   powershell -ExecutionPolicy Bypass -File scripts\uninstall-windows.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\uninstall-windows.ps1 -RemoveFiles
#
# KEEP THIS FILE ASCII-ONLY (Windows PowerShell 5.1 misreads UTF-8 without BOM).

param(
  [switch]$RemoveFiles,
  [switch]$WipeSession,
  [switch]$Quiet
)

$ErrorActionPreference = "Stop"
$Root = $null
try {
  $Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
} catch {
  $Root = Join-Path $env:USERPROFILE "shop-desktop"
}

function Write-Step([string]$Message) {
  if (-not $Quiet) { Write-Host $Message }
}

# Stop Tools + orphan Labels (Labels often stays after Tools quits) so files unlock.
Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | ForEach-Object {
  $cmd = $_.CommandLine
  if (-not $cmd) { return }
  $isLabels = ($cmd -match 'labels[\\/]+server\.mjs') -or ($cmd -match 'label-connect[\\/]+server\.mjs')
  $isTools = ($cmd -match 'shop-desktop') -or ($cmd -match 'Black Forest')
  if (-not ($isLabels -or $isTools)) { return }
  if ($_.ProcessId -eq $PID) { return }
  $procId = $_.ProcessId
  try {
    Write-Step "Stopping PID $procId..."
    $null = & taskkill.exe /PID $procId /T /F 2>$null
    if ($LASTEXITCODE -ne 0) {
      Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
    }
  } catch { }
}
Start-Sleep -Milliseconds 800

$disable = Join-Path $PSScriptRoot "disable-tools-autostart.ps1"
if (Test-Path $disable) {
  Write-Step "Disabling login autostart..."
  try {
    powershell -NoProfile -ExecutionPolicy Bypass -File $disable | Out-Null
  } catch { }
}

$taskName = "BlackForestShopDesktopUpdate"
$existing = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
if ($existing) {
  Write-Step "Removing update task $taskName..."
  Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
}

$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Black Forest Automotive"
$Desktop = [Environment]::GetFolderPath("Desktop")
$StartupDir = [Environment]::GetFolderPath("Startup")
$paths = @(
  (Join-Path $StartMenu "Black Forest Tools.lnk"),
  (Join-Path $StartMenu "Black Forest Shop Widget.lnk"),
  (Join-Path $Desktop "Black Forest Tools.lnk"),
  (Join-Path $Desktop "Black Forest Shop Widget.lnk"),
  (Join-Path $StartupDir "Black Forest Tools.lnk")
)
foreach ($p in $paths) {
  if (Test-Path -LiteralPath $p) {
    Write-Step "Removing $p"
    Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
  }
}
if (Test-Path -LiteralPath $StartMenu) {
  $left = @(Get-ChildItem -LiteralPath $StartMenu -ErrorAction SilentlyContinue)
  if ($left.Count -eq 0) {
    Remove-Item -LiteralPath $StartMenu -Force -ErrorAction SilentlyContinue
  }
}

if ($WipeSession) {
  $sessionDir = Join-Path $env:LOCALAPPDATA "blackforest-tools"
  if (Test-Path -LiteralPath $sessionDir) {
    Write-Step "Wiping session folder $sessionDir"
    Remove-Item -LiteralPath $sessionDir -Recurse -Force -ErrorAction SilentlyContinue
  }
}

if ($RemoveFiles) {
  $target = Join-Path $env:USERPROFILE "shop-desktop"
  if ($Root -and (Test-Path -LiteralPath $Root)) { $target = $Root }
  if (Test-Path -LiteralPath $target) {
    Write-Step "Removing install folder $target"
    # Leave this script's directory last; delete from a temp copy of the plan when needed.
    Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $target) {
      Write-Step "Some files were locked; remaining path: $target"
    }
  }
}

Write-Step "Black Forest Tools uninstall finished."
if (-not $RemoveFiles) {
  Write-Step "Checkout left in place. Pass -RemoveFiles to delete the shop-desktop folder."
}
if (-not $WipeSession) {
  Write-Step "Login session kept under %LOCALAPPDATA%\blackforest-tools (pass -WipeSession to clear)."
}
