# Black Forest shop look — explicit one-shot retrofit for owned Windows desks.
# Wallpaper, printer policy pointers, Tools login autostart, Desk install pointers.
# Boot logo out of scope. No always-on services beyond existing Tools autostart.
#
#   powershell -ExecutionPolicy Bypass -File scripts\apply-shop-look.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\apply-shop-look.ps1 -Yes -Json
#
# -Yes skips the interactive confirm (Tools Settings dialog already asked).
# -Json prints one JSON summary line for the Electron wizard.

param(
  [switch]$Yes,
  [switch]$Json,
  [switch]$SkipWallpaper,
  [switch]$SkipPrinters,
  [switch]$SkipAutostart,
  [switch]$SkipDesk
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Results = New-Object System.Collections.Generic.List[object]

function Add-Result {
  param(
    [string]$Id,
    [string]$Title,
    [bool]$Ok,
    [string]$Message,
    [string]$Hint = ""
  )
  $Results.Add([pscustomobject]@{
    id = $Id
    title = $Title
    ok = $Ok
    message = $Message
    hint = $Hint
  }) | Out-Null
  $mark = if ($Ok) { "OK" } else { "!!" }
  Write-Host "[$mark] $Title — $Message"
  if ($Hint) { Write-Host "     $Hint" }
}

function Confirm-Apply {
  if ($Yes) { return $true }
  Write-Host ""
  Write-Host "Apply Black Forest shop look on this PC?"
  Write-Host "  • Wallpaper (brand)"
  Write-Host "  • Printers (HP9130e default; DYMO never default)"
  Write-Host "  • Tools login autostart"
  Write-Host "  • Desk policy pointers (no force-install)"
  Write-Host "Boot logo is out of scope. One-shot only — no new background services."
  Write-Host ""
  $answer = Read-Host "Type YES to continue"
  return ($answer -eq "YES")
}

function Ensure-BrandWallpaper {
  $assets = Join-Path $Root "assets"
  $pngPath = Join-Path $assets "shop-wallpaper.png"
  $bmpPath = Join-Path $assets "shop-wallpaper.bmp"
  if (Test-Path $bmpPath) { return $bmpPath }
  if (Test-Path $pngPath) { return $pngPath }

  New-Item -ItemType Directory -Force -Path $assets | Out-Null
  Add-Type -AssemblyName System.Drawing
  $w = 1920
  $h = 1080
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  try {
    $g.Clear([System.Drawing.Color]::FromArgb(255, 12, 18, 28))
    $accent = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 5, 130, 255))
    $g.FillRectangle($accent, 0, ($h - 12), $w, 12)
    $titleFont = New-Object System.Drawing.Font "Segoe UI Semibold", 54, ([System.Drawing.FontStyle]::Bold)
    $subFont = New-Object System.Drawing.Font "Segoe UI", 22, ([System.Drawing.FontStyle]::Regular)
    $white = [System.Drawing.Brushes]::White
    $muted = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 180, 196, 214))
    $g.DrawString("BLACK FOREST", $titleFont, $white, 120, 400)
    $g.DrawString("Automotive  ·  shop desk", $subFont, $muted, 124, 490)
  } finally {
    $g.Dispose()
  }
  $bmp.Save($bmpPath, [System.Drawing.Imaging.ImageFormat]::Bmp)
  $bmp.Dispose()
  return $bmpPath
}

function Set-DesktopWallpaper([string]$ImagePath) {
  if (-not (Test-Path $ImagePath)) { throw "Wallpaper missing: $ImagePath" }
  $abs = (Resolve-Path $ImagePath).Path
  # Persist style: Fill (10) + wallpaper path under HKCU.
  $deskKey = "HKCU:\Control Panel\Desktop"
  Set-ItemProperty -Path $deskKey -Name WallpaperStyle -Value "10"
  Set-ItemProperty -Path $deskKey -Name TileWallpaper -Value "0"
  Set-ItemProperty -Path $deskKey -Name Wallpaper -Value $abs
  Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public class BfWallpaper {
  [DllImport("user32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
  public static extern bool SystemParametersInfo(int uAction, int uParam, string lpvParam, int fuWinIni);
}
"@
  $SPI_SETDESKWALLPAPER = 0x0014
  $UPDATE = 0x01 -bor 0x02
  if (-not [BfWallpaper]::SystemParametersInfo($SPI_SETDESKWALLPAPER, 0, $abs, $UPDATE)) {
    throw "SystemParametersInfo failed for wallpaper"
  }
}

function Get-PrinterNames {
  try {
    return @(Get-Printer | Select-Object -ExpandProperty Name)
  } catch {
    return @()
  }
}

function Apply-PrinterPolicy {
  $names = Get-PrinterNames
  if ($names.Count -eq 0) {
    Add-Result -Id "printers" -Title "Printers" -Ok $true `
      -Message "No printers found yet — install HP9130e when the office printer is online." `
      -Hint "DYMO LabelWriter must stay Labels-only (never OS default)."
    return
  }

  $dymoDefault = $false
  try {
    $current = (Get-CimInstance -ClassName Win32_Printer -Filter "Default=$true" -ErrorAction SilentlyContinue | Select-Object -First 1).Name
    if ($current -and ($current -match '(?i)dymo|labelwriter|label.?writer')) {
      $dymoDefault = $true
    }
  } catch { }

  $preferred = @(
    "HP9130e",
    "HP OfficeJet Pro 9130e",
    "HP OfficeJet Pro 9130e series",
    "OfficeJet Pro 9130e"
  )
  $match = $null
  foreach ($want in $preferred) {
    $hit = $names | Where-Object { $_ -eq $want -or $_ -like "*$want*" } | Select-Object -First 1
    if ($hit) { $match = $hit; break }
  }
  if (-not $match) {
    $match = $names | Where-Object { $_ -match '(?i)HP.*9130' } | Select-Object -First 1
  }

  if ($match) {
    try {
      $null = Get-Command Set-Printer -ErrorAction Stop
      Set-Printer -Name $match -PermissionDescriptor $null -ErrorAction SilentlyContinue
    } catch { }
    try {
      (Get-CimInstance -ClassName Win32_Printer -Filter "Name='$($match.Replace("'","''"))'").Default = $true
      # Prefer PrintUI when available — works without admin on per-user queues.
      rundll32 printui.dll,PrintUIEntry /y /n "$match" 2>$null
    } catch { }

    Add-Result -Id "printers" -Title "Printers" -Ok $true `
      -Message "Preferred office default: $match (HP9130e policy)." `
      -Hint $(if ($dymoDefault) { "DYMO was the default — switched toward HP. Confirm in Settings → Printers." } else { "DYMO LabelWriter must never be the OS default." })
  } else {
    Add-Result -Id "printers" -Title "Printers" -Ok $true `
      -Message "HP9130e not installed yet. Queues seen: $($names -join ', ')" `
      -Hint "Add HP OfficeJet Pro 9130e and set it default. Leave DYMO for Labels only."
  }
}

function Apply-Autostart {
  $enable = Join-Path $Root "scripts\enable-tools-autostart.ps1"
  if (-not (Test-Path $enable)) { throw "Missing $enable" }
  & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $enable
  if ($LASTEXITCODE -ne 0) { throw "enable-tools-autostart.ps1 exit $LASTEXITCODE" }
  Add-Result -Id "autostart" -Title "Autostart" -Ok $true `
    -Message "Black Forest Tools will start at login (Startup folder + Run key)." `
    -Hint "Disable later: scripts\disable-tools-autostart.ps1"
}

function Write-DeskPointers {
  $dir = Join-Path $env:LOCALAPPDATA "blackforest-tools"
  New-Item -ItemType Directory -Force -Path $dir | Out-Null
  $path = Join-Path $dir "desk-policy-pointers.txt"
  $desktopCopy = Join-Path ([Environment]::GetFolderPath("Desktop")) "Black Forest Desk — install pointers.txt"
  $text = @"
Black Forest Desk — policy pointers (shop PC)
Generated by Apply shop look. Not a force-install.

Firefox (preferred on Logan's desk)
  • Install Mozilla-signed Desk from AMO Hub → about:addons → Install Add-on From File
  • Use the real default Firefox profile — never create a new profile
  • Temporary Add-on / about:debugging is not durable

Chrome / Edge (coworker desks)
  • Download: https://github.com/BlackForestPorsche/label-connect/releases/latest/download/Black.Forest.Desk-chromium.zip
  • chrome://extensions → Developer mode → Load unpacked
  • Shop OU force-install via Google Admin / Edge management when the CWS ID is ready

Privacy / policy page
  • https://shop.blackforestautomotive.com/desk-privacy

Downloads (Setup + Desk links)
  • https://shop.blackforestautomotive.com/downloads

Local bridges on this PC
  • Tools session bridge: http://127.0.0.1:8788
  • Labels print service: http://127.0.0.1:8080
  • Keep Black Forest Tools running so Desk can sync login / Create RO print
"@
  Set-Content -Path $path -Value $text -Encoding UTF8
  try {
    Set-Content -Path $desktopCopy -Value $text -Encoding UTF8
  } catch {
    $desktopCopy = $null
  }
  Add-Result -Id "desk" -Title "Desk policy pointers" -Ok $true `
    -Message "Wrote $path$(if ($desktopCopy) { " and a Desktop copy" } else { "" })." `
    -Hint "Desk is still installed by a person at the desk — this only leaves the checklist."
}

# --- main ---
Write-Host "Black Forest — Apply shop look"
Write-Host "Checkout: $Root"

if (-not (Confirm-Apply)) {
  Write-Host "Cancelled — nothing changed."
  if ($Json) {
    Write-Output (@{ ok = $false; cancelled = $true; results = @() } | ConvertTo-Json -Compress)
  }
  exit 2
}

if (-not $SkipWallpaper) {
  try {
    $image = Ensure-BrandWallpaper
    Set-DesktopWallpaper -ImagePath $image
    Add-Result -Id "wallpaper" -Title "Wallpaper" -Ok $true -Message "Desktop wallpaper set ($image)."
  } catch {
    Add-Result -Id "wallpaper" -Title "Wallpaper" -Ok $false -Message $_.Exception.Message
  }
}

if (-not $SkipPrinters) {
  try {
    Apply-PrinterPolicy
  } catch {
    Add-Result -Id "printers" -Title "Printers" -Ok $false -Message $_.Exception.Message `
      -Hint "Set HP9130e as default manually; never make DYMO the OS default."
  }
}

if (-not $SkipAutostart) {
  try {
    Apply-Autostart
  } catch {
    Add-Result -Id "autostart" -Title "Autostart" -Ok $false -Message $_.Exception.Message
  }
}

if (-not $SkipDesk) {
  try {
    Write-DeskPointers
  } catch {
    Add-Result -Id "desk" -Title "Desk policy pointers" -Ok $false -Message $_.Exception.Message
  }
}

$failed = @($Results | Where-Object { -not $_.ok })
$ok = ($failed.Count -eq 0)
Write-Host ""
if ($ok) {
  Write-Host "Shop look applied."
} else {
  Write-Host "Shop look finished with $($failed.Count) issue(s)."
}

if ($Json) {
  $payload = [pscustomobject]@{
    ok = $ok
    cancelled = $false
    results = $Results
  }
  Write-Output ($payload | ConvertTo-Json -Compress -Depth 5)
}

if ($ok) { exit 0 } else { exit 1 }
