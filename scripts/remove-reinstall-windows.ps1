# Remove Black Forest Tools from this Windows desk, then reinstall via Setup.
# One-click path for the shop Downloads page (same spirit as re-running
# install-linux-desk.sh). Keeps %LOCALAPPDATA%\blackforest-tools session data
# unless -WipeSession. Always deletes %USERPROFILE%\shop-desktop then runs Setup.
#
#   powershell -ExecutionPolicy Bypass -File scripts\remove-reinstall-windows.ps1
#
# Compiled by CI to Black.Forest.Tools-Remove-Reinstall.exe for Downloads.
# Self-contained so the compiled exe works without an existing checkout.
# KEEP THIS FILE ASCII-ONLY (Windows PowerShell 5.1 misreads UTF-8 without BOM).

param(
  [switch]$WipeSession,
  [string]$SetupUrl = "https://github.com/BlackForestPorsche/shop-desktop/releases/latest/download/Black.Forest.Tools-Setup.exe"
)

$ErrorActionPreference = "Stop"

Write-Host "Black Forest Tools - Remove and reinstall"
Write-Host "This removes the current install, then runs Setup again."
Write-Host ""

# Labels is part of Tools but may outlive the Tools window (Desk print).
# Kill orphan Labels (node/electron + labels\server.mjs) plus Tools.
function Stop-ToolsProcesses {
  Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | ForEach-Object {
    $cmd = $_.CommandLine
    if (-not $cmd) { return }
    $isLabels = ($cmd -match 'labels[\\/]+server\.mjs') -or ($cmd -match 'label-connect[\\/]+server\.mjs')
    $isTools = ($cmd -match 'shop-desktop') -or ($cmd -match 'Black Forest')
    if (-not ($isLabels -or $isTools)) { return }
    if ($_.ProcessId -eq $PID) { return }
    $procId = $_.ProcessId
    try {
      Write-Host "Stopping PID $procId..."
      $null = & taskkill.exe /PID $procId /T /F 2>$null
      if ($LASTEXITCODE -ne 0) {
        Stop-Process -Id $procId -Force -ErrorAction SilentlyContinue
      }
    } catch { }
  }
  Start-Sleep -Milliseconds 800
}

function Clear-ToolsInstall {
  param([switch]$WipeSessionData)

  Stop-ToolsProcesses

  $disable = Join-Path $env:USERPROFILE "shop-desktop\scripts\disable-tools-autostart.ps1"
  if (Test-Path $disable) {
    Write-Host "Disabling login autostart..."
    try { powershell -NoProfile -ExecutionPolicy Bypass -File $disable | Out-Null } catch { }
  } else {
    $startup = Join-Path ([Environment]::GetFolderPath("Startup")) "Black Forest Tools.lnk"
    if (Test-Path $startup) { Remove-Item -LiteralPath $startup -Force -ErrorAction SilentlyContinue }
    $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (Get-ItemProperty -Path $runKey -Name "BlackForestTools" -ErrorAction SilentlyContinue) {
      Remove-ItemProperty -Path $runKey -Name "BlackForestTools" -ErrorAction SilentlyContinue
    }
  }

  $taskName = "BlackForestShopDesktopUpdate"
  if (Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue) {
    Write-Host "Removing update task $taskName..."
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
  }

  $StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Black Forest Automotive"
  $Desktop = [Environment]::GetFolderPath("Desktop")
  $StartupDir = [Environment]::GetFolderPath("Startup")
  foreach ($p in @(
      (Join-Path $StartMenu "Black Forest Tools.lnk"),
      (Join-Path $StartMenu "Black Forest Shop Widget.lnk"),
      (Join-Path $Desktop "Black Forest Tools.lnk"),
      (Join-Path $Desktop "Black Forest Shop Widget.lnk"),
      (Join-Path $StartupDir "Black Forest Tools.lnk")
    )) {
    if (Test-Path -LiteralPath $p) {
      Write-Host "Removing $p"
      Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
    }
  }
  if (Test-Path -LiteralPath $StartMenu) {
    $left = @(Get-ChildItem -LiteralPath $StartMenu -ErrorAction SilentlyContinue)
    if ($left.Count -eq 0) {
      Remove-Item -LiteralPath $StartMenu -Force -ErrorAction SilentlyContinue
    }
  }

  if ($WipeSessionData) {
    $sessionDir = Join-Path $env:LOCALAPPDATA "blackforest-tools"
    if (Test-Path -LiteralPath $sessionDir) {
      Write-Host "Wiping session folder $sessionDir"
      Remove-Item -LiteralPath $sessionDir -Recurse -Force -ErrorAction SilentlyContinue
    }
  }

  $target = Join-Path $env:USERPROFILE "shop-desktop"
  if (Test-Path -LiteralPath $target) {
    Write-Host "Removing install folder $target"
    Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $target) {
      Write-Host "Some files were locked; remaining path: $target"
    }
  }
}

Write-Host "==> Uninstalling..."
Clear-ToolsInstall -WipeSessionData:$WipeSession

Write-Host ""
Write-Host "==> Downloading Setup..."
$setupPath = Join-Path $env:TEMP ("Black.Forest.Tools-Setup-" + [Guid]::NewGuid().ToString("n") + ".exe")
try {
  Invoke-WebRequest -Uri $SetupUrl -OutFile $setupPath -UseBasicParsing
} catch {
  throw "Could not download Setup from $SetupUrl. $($_.Exception.Message)"
}
if (-not (Test-Path $setupPath) -or (Get-Item $setupPath).Length -lt 1000) {
  throw "Setup download looks empty: $setupPath"
}

Write-Host "==> Running Setup..."
$p = Start-Process -FilePath $setupPath -Wait -PassThru
$code = $p.ExitCode
try { Remove-Item -LiteralPath $setupPath -Force -ErrorAction SilentlyContinue } catch { }

if ($code -ne 0) {
  throw "Setup exited with code $code"
}

Write-Host ""
Write-Host "Remove and reinstall finished. Tools should be open (or use Start Menu)."
if (-not $WipeSession) {
  Write-Host "Desk login session was kept under %LOCALAPPDATA%\blackforest-tools."
}
