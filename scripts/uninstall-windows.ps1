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

# Remove the saved sign-in: tell the shop to end the session, then delete only the
# cookie stores of Tools, the widget and the Tauri app. Game saves, window settings
# and preferences live in other files and stay. Returns the paths that are still there.
# The same function is in uninstall-windows.ps1 and remove-reinstall-windows.ps1:
# the reinstall program must work without a checkout. Keep both copies equal.
function Clear-ToolsSignIn {
  param(
    [string]$RoamingDir = $env:APPDATA,
    [string]$LocalDir = $env:LOCALAPPDATA,
    [string]$ShopBase = "https://shop.blackforestautomotive.com"
  )
  $sessionDir = Join-Path $LocalDir "blackforest-tools"
  $token = ""
  try {
    $saved = Get-Content -LiteralPath (Join-Path $sessionDir "widget-session.json") -Raw -ErrorAction Stop | ConvertFrom-Json
    $token = [string]$saved.token
  } catch { }
  if ($token) {
    try {
      [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
      Invoke-WebRequest -Uri "$ShopBase/api/widget/logout" -Method Post -UseBasicParsing -TimeoutSec 10 `
        -Headers @{ Authorization = "Bearer $token"; Accept = "application/json" } | Out-Null
    } catch {
      Write-Warning "The shop did not confirm the sign-out. The local sign-in is removed anyway."
    }
  }

  $profiles = @(Join-Path $LocalDir "com.blackforestautomotive.tools.tauri\EBWebView\Default")
  foreach ($name in @("Black Forest Tools", "Black Forest Shop Widget", "blackforest-tools", "BlackForestTools")) {
    $userData = Join-Path $RoamingDir $name
    $profiles += $userData
    $partitions = Join-Path $userData "Partitions"
    if (Test-Path -LiteralPath $partitions) {
      $profiles += @(Get-ChildItem -LiteralPath $partitions -Directory | ForEach-Object { $_.FullName })
    }
  }
  $targets = @($sessionDir)
  foreach ($dir in $profiles) {
    foreach ($file in @("Network\Cookies", "Network\Cookies-journal", "Cookies", "Cookies-journal")) {
      $targets += (Join-Path $dir $file)
    }
  }
  foreach ($target in $targets) {
    if (-not (Test-Path -LiteralPath $target)) { continue }
    Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $target) {
      Start-Sleep -Milliseconds 700
      Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $target) {
      Write-Warning "Could not delete $target. The last person may still be signed in."
      $target
    }
  }
}

# HARD stop Tools/Electron/Labels (taskkill /F /T) so files unlock.
$uninstallRoot = $Root
try { $uninstallRoot = [IO.Path]::GetFullPath($Root).TrimEnd('\', '/') } catch { }
Write-Step "Hard-stopping Tools, Electron, and Labels under $uninstallRoot..."
for ($round = 1; $round -le 3; $round++) {
  $hit = @{}
  Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | ForEach-Object {
    $procId = $_.ProcessId
    if (-not $procId -or $procId -eq $PID) { return }
    $cmd = [string]$_.CommandLine
    $exe = [string]$_.ExecutablePath
    $name = [string]$_.Name
    $ours = $false
    if ($cmd -match 'labels[\\/]+server\.mjs' -or $cmd -match 'label-connect[\\/]+server\.mjs') { $ours = $true }
    if ($cmd -match 'shop-desktop' -or $cmd -match 'Black Forest') { $ours = $true }
    if ($uninstallRoot -and $cmd -and ($cmd.IndexOf($uninstallRoot, [StringComparison]::OrdinalIgnoreCase) -ge 0)) { $ours = $true }
    if ($exe -and $uninstallRoot -and $exe.StartsWith($uninstallRoot, [StringComparison]::OrdinalIgnoreCase)) { $ours = $true }
    if ($ours) { $hit[$procId] = $name }
  }
  foreach ($procName in @("electron", "node")) {
    Get-Process -Name $procName -ErrorAction SilentlyContinue | ForEach-Object {
      if ($_.Id -eq $PID) { return }
      try {
        $p = [string]$_.Path
        if ($p -and $uninstallRoot -and $p.StartsWith($uninstallRoot, [StringComparison]::OrdinalIgnoreCase)) {
          $hit[$_.Id] = $procName
        }
      } catch { }
    }
  }
  if ($hit.Count -eq 0) { break }
  foreach ($procId in @($hit.Keys)) {
    Write-Step "taskkill /F /T PID $procId ($($hit[$procId]))"
    try { & taskkill.exe /PID $procId /T /F 2>$null | Out-Null } catch { }
  }
  Start-Sleep -Milliseconds 900
}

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
  Write-Step "Wiping the saved sign-in..."
  $null = Clear-ToolsSignIn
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
