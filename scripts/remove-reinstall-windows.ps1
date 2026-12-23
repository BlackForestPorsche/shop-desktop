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

# HARD stop only (taskkill /F /T). Same rules as Setup bootstrap.
function Stop-ToolsProcesses {
  param(
    [string]$InstallRoot = (Join-Path $env:USERPROFILE "shop-desktop"),
    [int]$Rounds = 3
  )
  $root = $InstallRoot
  try { $root = [IO.Path]::GetFullPath($InstallRoot).TrimEnd('\', '/') } catch { }
  Write-Host "Hard-stopping Tools, Electron, and Labels under $root (taskkill /F /T)..."
  for ($round = 1; $round -le $Rounds; $round++) {
    $hit = @{}
    try {
      Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | ForEach-Object {
        $procId = $_.ProcessId
        if (-not $procId -or $procId -eq $PID) { return }
        $cmd = [string]$_.CommandLine
        $exe = [string]$_.ExecutablePath
        $name = [string]$_.Name
        $ours = $false
        if ($cmd -match 'labels[\\/]+server\.mjs' -or $cmd -match 'label-connect[\\/]+server\.mjs') { $ours = $true }
        if ($cmd -match 'shop-desktop' -or $cmd -match 'Black Forest') { $ours = $true }
        if ($root -and $cmd -and ($cmd.IndexOf($root, [StringComparison]::OrdinalIgnoreCase) -ge 0)) { $ours = $true }
        if ($exe -and $root -and $exe.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { $ours = $true }
        if ($exe -and ($exe -match '[\\/]shop-desktop[\\/]')) { $ours = $true }
        if ($ours) { $hit[$procId] = $name }
      }
    } catch { }
    foreach ($procName in @("electron", "node")) {
      Get-Process -Name $procName -ErrorAction SilentlyContinue | ForEach-Object {
        if ($_.Id -eq $PID) { return }
        try {
          $p = [string]$_.Path
          if ($p -and $root -and $p.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
            $hit[$_.Id] = $procName
          }
        } catch { }
      }
    }
    if ($hit.Count -eq 0) { break }
    foreach ($procId in @($hit.Keys)) {
      Write-Host "taskkill /F /T PID $procId ($($hit[$procId]))"
      try { & taskkill.exe /PID $procId /T /F 2>$null | Out-Null } catch { }
    }
    Start-Sleep -Milliseconds 900
  }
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
    Write-Host "Wiping the saved sign-in..."
    $null = Clear-ToolsSignIn
  }

  $target = Join-Path $env:USERPROFILE "shop-desktop"
  if (Test-Path -LiteralPath $target) {
    Stop-ToolsProcesses -InstallRoot $target
    Write-Host "Removing install folder $target"
    Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $target) {
      Start-Sleep -Milliseconds 700
      Stop-ToolsProcesses -InstallRoot $target
      Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $target) {
      throw "Cannot remove $target (still locked after taskkill). End node.exe and electron.exe under shop-desktop in Task Manager, then run Remove again."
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
