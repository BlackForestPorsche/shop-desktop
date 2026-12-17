# Install Black Forest Tools shortcuts + login autostart for this Windows user.
# Run from a git checkout so Shop → Check for desktop app updates can git pull.
#   powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1 -NoAutostart
#
# First-time desk install without browsing GitHub: scripts\bootstrap-windows.ps1
# Shop desks get login autostart by default (Startup folder + Run key).

param(
  [switch]$NoAutostart
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Black Forest Automotive"
$Desktop = [Environment]::GetFolderPath("Desktop")
$LaunchTools = Join-Path $Root "scripts\launch-tools.vbs"
$LaunchWidget = Join-Path $Root "scripts\launch-widget.vbs"

function Ensure-Npm {
  if (-not (Get-Command npm -ErrorAction SilentlyContinue)) {
    throw "Install Node.js (LTS) from https://nodejs.org so npm is on PATH, then re-run."
  }
}

function Ensure-Git {
  # Git powers the 30-minute background pull. Setup can install/update from a
  # zip without it, so missing git must not block shortcuts or a Setup refresh.
  if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Write-Host "Git not on PATH — shortcuts still work. Run Setup again to update, or install Git from https://git-scm.com for the 30-minute pull."
  }
}

function Ensure-Packages {
  if (-not (Test-Path (Join-Path $Root "node_modules\electron"))) {
    Write-Host "Installing packages..."
    Push-Location $Root
    try {
      npm install
    } finally {
      Pop-Location
    }
  }
  $labelsMarker = Join-Path $Root "labels\node_modules\pdf-lib"
  if (-not (Test-Path $labelsMarker)) {
    Write-Host "Installing Labels server dependencies..."
    Push-Location (Join-Path $Root "labels")
    try {
      npm install --omit=dev
    } finally {
      Pop-Location
    }
  }
}

function New-Shortcut {
  param(
    [Parameter(Mandatory = $true)][string]$Path,
    [Parameter(Mandatory = $true)][string]$TargetPath,
    [string]$Arguments = "",
    [string]$WorkingDirectory = $Root,
    [string]$IconLocation = "",
    [string]$Description = ""
  )
  $shell = New-Object -ComObject WScript.Shell
  $sc = $shell.CreateShortcut($Path)
  $sc.TargetPath = $TargetPath
  $sc.Arguments = $Arguments
  $sc.WorkingDirectory = $WorkingDirectory
  if ($IconLocation) { $sc.IconLocation = $IconLocation }
  if ($Description) { $sc.Description = $Description }
  $sc.Save()
}

Ensure-Git
Ensure-Npm
Ensure-Packages

New-Item -ItemType Directory -Force -Path $StartMenu | Out-Null

$electronExe = Join-Path $Root "node_modules\electron\dist\electron.exe"
$brandIcon = Join-Path $Root "assets\icon.ico"
if (-not (Test-Path $brandIcon)) {
  # Build-time / first install: materialize PNG+ICO from the shop favicon.
  $ensureIcon = Join-Path $Root "scripts\ensure-icon.js"
  if ((Test-Path $ensureIcon) -and (Get-Command node -ErrorAction SilentlyContinue)) {
    try { & node $ensureIcon | Out-Null } catch { }
  }
}
# Stamp the brand into electron.exe so the taskbar is not the stock Electron atom.
$brandScript = Join-Path $Root "scripts\brand-electron-icon.js"
if ((Test-Path $brandScript) -and (Test-Path $electronExe) -and (Get-Command node -ErrorAction SilentlyContinue)) {
  try { & node $brandScript | Out-Null } catch { }
}
$iconLocation = if (Test-Path $brandIcon) {
  $brandIcon
} elseif (Test-Path $electronExe) {
  "$electronExe,0"
} else {
  ""
}

# Prefer VBS launchers: they always pass `electron .` with WorkingDirectory = checkout.
# Pointing a shortcut at electron.exe with a bad/missing app path opens the default
# Electron welcome page instead of Black Forest Tools.
#
# Start Menu / Desktop TargetPath must be an .exe (wscript.exe), not the .vbs file.
# Windows Start search often skips shortcuts whose TargetPath is a script — Cap'n
# symptom: Tools installed but "not searchable in Start". Same pattern as the
# HKCU Run key in enable-tools-autostart.ps1.
$wscriptExe = Join-Path $env:SystemRoot "System32\wscript.exe"
if (-not (Test-Path -LiteralPath $wscriptExe)) { $wscriptExe = "wscript.exe" }

if ((Test-Path $LaunchTools) -and (Test-Path $electronExe)) {
  $launchTarget = $wscriptExe
  $toolsArgs = "//nologo `"$LaunchTools`""
  $widgetTarget = $wscriptExe
  if (Test-Path $LaunchWidget) {
    $widgetArgs = "//nologo `"$LaunchWidget`""
  } else {
    $widgetArgs = "//nologo `"$LaunchTools`" --widget"
  }
} elseif (Test-Path $electronExe) {
  # Fallback if VBS files are missing: electron.exe with "." (not a bare absolute PathInfo).
  $launchTarget = $electronExe
  $toolsArgs = "."
  $widgetArgs = ". --widget"
  $widgetTarget = $electronExe
} else {
  $npmCmdInfo = Get-Command npm.cmd -ErrorAction SilentlyContinue
  if (-not $npmCmdInfo) { $npmCmdInfo = Get-Command npm }
  $launchTarget = $npmCmdInfo.Source
  $toolsArgs = "start"
  $widgetArgs = "run widget"
  $widgetTarget = $launchTarget
}

New-Shortcut `
  -Path (Join-Path $StartMenu "Black Forest Tools.lnk") `
  -TargetPath $launchTarget `
  -Arguments $toolsArgs `
  -WorkingDirectory $Root `
  -IconLocation $iconLocation `
  -Description "Live window for shop.blackforestautomotive.com"

New-Shortcut `
  -Path (Join-Path $Desktop "Black Forest Tools.lnk") `
  -TargetPath $launchTarget `
  -Arguments $toolsArgs `
  -WorkingDirectory $Root `
  -IconLocation $iconLocation `
  -Description "Live window for shop.blackforestautomotive.com"

New-Shortcut `
  -Path (Join-Path $StartMenu "Black Forest Shop Widget.lnk") `
  -TargetPath $widgetTarget `
  -Arguments $widgetArgs `
  -WorkingDirectory $Root `
  -IconLocation $iconLocation `
  -Description "Shop widget windows (lot / book-today / notes)"

New-Shortcut `
  -Path (Join-Path $Desktop "Black Forest Shop Widget.lnk") `
  -TargetPath $widgetTarget `
  -Arguments $widgetArgs `
  -WorkingDirectory $Root `
  -IconLocation $iconLocation `
  -Description "Shop widget windows (lot / book-today / notes)"

# 30-minute user task that fast-forwards this git checkout (same spirit as Plasma timer).
# Launch via wscript + background-update.vbs (window style 0). powershell.exe -WindowStyle
# Hidden still flashes a console, and git.exe / npm.cmd are console-subsystem too.
$updateScript = Join-Path $Root "scripts\update-git-checkout.ps1"
$updateVbs = Join-Path $Root "scripts\background-update.vbs"
if ((Test-Path $updateScript) -and (Test-Path $updateVbs)) {
  $taskName = "BlackForestShopDesktopUpdate"
  $existing = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
  if ($existing) {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false
  }
  $action = New-ScheduledTaskAction `
    -Execute "wscript.exe" `
    -Argument "//B `"$updateVbs`"" `
    -WorkingDirectory $Root
  $trigger = New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes(5) -RepetitionInterval (New-TimeSpan -Minutes 30) -RepetitionDuration (New-TimeSpan -Days 3650)
  $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable `
    -ExecutionTimeLimit (New-TimeSpan -Minutes 20) -MultipleInstances IgnoreNew
  Register-ScheduledTask `
    -TaskName $taskName `
    -Action $action `
    -Trigger $trigger `
    -Settings $settings `
    -Description "Pull shop-desktop from GitHub and npm install when main moves (hidden)" | Out-Null
  Write-Host "Auto-update task: $taskName (every 30 minutes, hidden via wscript)"
}

$sessionDir = Join-Path $env:LOCALAPPDATA "blackforest-tools"
New-Item -ItemType Directory -Force -Path $sessionDir | Out-Null

if (-not $NoAutostart) {
  Write-Host ""
  Write-Host "Enabling start at login..."
  powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $Root "scripts\enable-tools-autostart.ps1")
} else {
  Write-Host ""
  Write-Host "Login autostart skipped (-NoAutostart)."
  Write-Host "Enable later: powershell -ExecutionPolicy Bypass -File `"$Root\scripts\enable-tools-autostart.ps1`""
}

Write-Host ""
Write-Host "Black Forest Tools shortcuts are ready."
Write-Host "Start Menu: $StartMenu"
Write-Host "Widget session folder: $sessionDir"
Write-Host ""
Write-Host "Run Tools:  npm start   (widget: npm run widget)"
Write-Host "Disable login start: scripts\disable-tools-autostart.ps1"
