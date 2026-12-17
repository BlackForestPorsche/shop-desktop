# Black Forest Tools - Windows Setup (desk folder + shortcuts + auto-update)
# Compiled by CI to Black.Forest.Tools-Setup.exe for the shop Downloads page.
# Desk users should not need to browse GitHub Releases.
#
# Cap'n contract: running Setup alone must update Tools to latest. Git is
# helpful when it works; it is NOT required. When git is missing or fetch
# fails, Setup downloads the main branch zip from GitHub and installs that.
#
# Needs Node/npm on PATH (will try winget if missing). Optionally installs
# Git via winget for the 30-minute background pull. Syncs
# %USERPROFILE%\shop-desktop, npm install, install-windows.ps1 (Tools +
# shortcuts + update task + login autostart), then launches Tools.
# KEEP THIS FILE ASCII-ONLY (Windows PowerShell 5.1 misreads UTF-8 without BOM).

$ErrorActionPreference = "Stop"
# Hide Expand-Archive / Invoke-WebRequest progress bars - Cap'n thought Setup
# finished when the zip bar completed, then the window vanished on a later error.
$ProgressPreference = "SilentlyContinue"
$RepoUrl = "https://github.com/BlackForestPorsche/shop-desktop.git"
$ZipUrl = "https://github.com/BlackForestPorsche/shop-desktop/archive/refs/heads/main.zip"
$Target = Join-Path $env:USERPROFILE "shop-desktop"
$Branch = "main"
$SetupFailed = $false

function Write-Step([string]$Message) {
  Write-Host ""
  Write-Host "==> $Message"
}

function Wait-SetupClose {
  Write-Host ""
  Write-Host "Press Enter to close Setup."
  try { [void][Console]::ReadLine() } catch { Start-Sleep -Seconds 12 }
}

function Refresh-Path {
  $env:Path = [System.Environment]::GetEnvironmentVariable("Path", "Machine") + ";" +
    [System.Environment]::GetEnvironmentVariable("Path", "User")
}

function Ensure-Cmd {
  param(
    [Parameter(Mandatory = $true)][string]$Name,
    [Parameter(Mandatory = $true)][string]$WingetId,
    [Parameter(Mandatory = $true)][string]$HintUrl,
    [switch]$Optional
  )
  if (Get-Command $Name -ErrorAction SilentlyContinue) { return $true }
  if (Get-Command winget -ErrorAction SilentlyContinue) {
    Write-Step "Installing $Name via winget ($WingetId)..."
    try {
      winget install --id $WingetId -e --accept-source-agreements --accept-package-agreements
    } catch {
      Write-Host "winget install for $Name failed: $($_.Exception.Message)"
    }
    Refresh-Path
  }
  if (Get-Command $Name -ErrorAction SilentlyContinue) { return $true }
  if ($Optional) {
    Write-Host "Optional tool missing: $Name (continuing without it). Hint: $HintUrl"
    return $false
  }
  throw "Need $Name on PATH. Install from $HintUrl then run Setup again."
}

function Invoke-SetupGit {
  param([Parameter(Mandatory = $true)][string[]]$GitArgs)
  & git -c "safe.directory=*" -c "credential.helper=" -c "http.https://github.com/.extraheader=" @GitArgs
  return $LASTEXITCODE
}

# HARD stop only (taskkill /F /T). Labels stays up after Tools quits for Desk print
# (orphan node.exe / electron.exe). Cap'n: Setup must kill these BEFORE zip/npm/replace.
function Stop-ShopDesktopProcesses {
  param(
    [string]$InstallRoot = $Target,
    [int]$Rounds = 3
  )
  $root = $InstallRoot
  try { $root = [IO.Path]::GetFullPath($InstallRoot).TrimEnd('\', '/') } catch { }
  Write-Step "Hard-stopping Tools, Electron, and Labels under $root (taskkill /F /T)..."
  $total = 0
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
        if (-not $ours -and $name -match '^(?i:electron|node)\.exe$' -and $exe -and $root -and $exe.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
          $ours = $true
        }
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
    if ($hit.Count -eq 0) {
      if ($round -eq 1 -and $total -eq 0) { Write-Host "No Tools/Electron/Labels holders found." }
      break
    }
    foreach ($procId in @($hit.Keys)) {
      Write-Host "taskkill /F /T PID $procId ($($hit[$procId]))"
      try { & taskkill.exe /PID $procId /T /F 2>$null | Out-Null } catch { }
      $total++
    }
    Start-Sleep -Milliseconds 900
  }
  if ($total -gt 0) { Write-Host "Hard-stopped $total process tree(s)." }
}

function Sync-FromZipball {
  # Cap'n: kill holders BEFORE Expand-Archive / Replace - not after the zip bar.
  Stop-ShopDesktopProcesses
  Write-Step "Downloading latest Tools zip (no git required)..."
  $zipPath = Join-Path $env:TEMP ("BlackForestTools-main-" + [Guid]::NewGuid().ToString("n") + ".zip")
  $extractRoot = Join-Path $env:TEMP ("BlackForestTools-extract-" + [Guid]::NewGuid().ToString("n"))
  try {
    Invoke-WebRequest -Uri $ZipUrl -OutFile $zipPath -UseBasicParsing
    if (-not (Test-Path $zipPath) -or (Get-Item $zipPath).Length -lt 10000) {
      throw "Zip download looks empty from $ZipUrl"
    }
    Write-Host "Zip downloaded ($([Math]::Round((Get-Item $zipPath).Length / 1MB, 1)) MB). Extracting..."
    New-Item -ItemType Directory -Force -Path $extractRoot | Out-Null
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractRoot -Force
    $inner = Get-ChildItem -LiteralPath $extractRoot -Directory | Select-Object -First 1
    if (-not $inner) { throw "Zip had no folder inside" }

    if (Test-Path -LiteralPath $Target) {
      Stop-ShopDesktopProcesses
      Write-Host "Replacing existing install at $Target"
      Remove-Item -LiteralPath $Target -Recurse -Force -ErrorAction SilentlyContinue
      if (Test-Path -LiteralPath $Target) {
        Start-Sleep -Milliseconds 700
        Stop-ShopDesktopProcesses
        Remove-Item -LiteralPath $Target -Recurse -Force -ErrorAction SilentlyContinue
      }
      if (Test-Path -LiteralPath $Target) {
        $bak = "$Target.bak-$(Get-Date -Format 'yyyyMMddHHmmss')"
        Write-Host "Some files still locked; moving aside to $bak"
        try {
          Move-Item -LiteralPath $Target -Destination $bak -Force
        } catch {
          throw "Cannot replace $Target (still locked after taskkill). In Task Manager end node.exe and electron.exe under shop-desktop, close Explorer on that folder, then run Setup again. Detail: $($_.Exception.Message)"
        }
      }
    }
    New-Item -ItemType Directory -Force -Path $Target | Out-Null
    Copy-Item -Path (Join-Path $inner.FullName "*") -Destination $Target -Recurse -Force
    if (-not (Test-Path (Join-Path $Target "package.json"))) {
      throw "Zip install missing package.json under $Target"
    }
    if (-not (Test-Path (Join-Path $Target "scripts\install-windows.ps1"))) {
      throw "Zip install missing scripts\install-windows.ps1 under $Target"
    }
    Write-Host "Installed from zip into $Target"
  } finally {
    try { if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue } } catch { }
    try { if (Test-Path -LiteralPath $extractRoot) { Remove-Item -LiteralPath $extractRoot -Recurse -Force -ErrorAction SilentlyContinue } } catch { }
  }
}

function Try-GitUpdate {
  if (-not (Get-Command git -ErrorAction SilentlyContinue)) { return $false }
  $gitDir = Join-Path $Target ".git"
  if (-not (Test-Path -LiteralPath $gitDir)) { return $false }

  Write-Step "Updating existing git checkout..."
  $env:GIT_TERMINAL_PROMPT = "0"
  $env:GCM_INTERACTIVE = "never"
  $fetchExit = Invoke-SetupGit -GitArgs @("-C", $Target, "fetch", "--quiet", "origin", $Branch)
  if ($fetchExit -ne 0) {
    Write-Host "git fetch failed; will use zip instead."
    return $false
  }
  Invoke-SetupGit -GitArgs @("-C", $Target, "checkout", $Branch) | Out-Null
  $mergeExit = Invoke-SetupGit -GitArgs @("-C", $Target, "merge", "--ff-only", "origin/$Branch")
  if ($mergeExit -ne 0) {
    Write-Host "Could not fast-forward (local changes?); will use zip instead."
    return $false
  }
  return $true
}

function Try-GitClone {
  if (-not (Get-Command git -ErrorAction SilentlyContinue)) { return $false }
  if (Test-Path -LiteralPath $Target) { return $false }
  Write-Step "Cloning shop-desktop..."
  $env:GIT_TERMINAL_PROMPT = "0"
  $env:GCM_INTERACTIVE = "never"
  $cloneExit = Invoke-SetupGit -GitArgs @("clone", "--branch", $Branch, "--single-branch", $RepoUrl, $Target)
  if ($cloneExit -ne 0) {
    Write-Host "git clone failed; will use zip instead."
    return $false
  }
  return $true
}

function Invoke-NpmInstall {
  param([Parameter(Mandatory = $true)][string]$WorkDir)
  # npm.cmd is a batch file; call through cmd.exe so LASTEXITCODE is reliable.
  $npmCmd = Get-Command npm.cmd -ErrorAction SilentlyContinue
  if (-not $npmCmd) { $npmCmd = Get-Command npm -ErrorAction SilentlyContinue }
  if (-not $npmCmd) { throw "npm not on PATH after Ensure-Cmd" }
  $prev = Get-Location
  try {
    Set-Location -LiteralPath $WorkDir
    if ($npmCmd.Source -match '\.cmd$') {
      $p = Start-Process -FilePath "cmd.exe" -ArgumentList @("/c", "`"$($npmCmd.Source)`"", "install") -WorkingDirectory $WorkDir -Wait -PassThru -NoNewWindow
      if ($p.ExitCode -ne 0) { throw "npm install failed (exit $($p.ExitCode))" }
    } else {
      & $npmCmd.Source install
      if ($LASTEXITCODE -ne 0) { throw "npm install failed (exit $LASTEXITCODE)" }
    }
  } finally {
    Set-Location -LiteralPath $prev.Path
  }
  $electronExe = Join-Path $WorkDir "node_modules\electron\dist\electron.exe"
  if (-not (Test-Path -LiteralPath $electronExe)) {
    throw "npm install finished but electron.exe is missing: $electronExe"
  }
}

try {
  Write-Host "Black Forest Tools Setup"
  Write-Host "Installs or updates Tools under $Target."
  Write-Host "Git is optional - Setup can update from a zip when git is unavailable."

  # Elevated Setup writes Start Menu / Desktop / AppData into the elevated user's
  # profile. Desk search then finds nothing under the normal login account.
  try {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($id)
    if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
      Write-Host ""
      Write-Host "WARNING: Setup is running as Administrator."
      Write-Host "Shortcuts go into THIS account's Start Menu ($env:APPDATA\...\Programs)."
      Write-Host "If this is not your everyday login, close Setup and run it without"
      Write-Host "'Run as administrator' (double-click is enough; More info -> Run anyway)."
      Write-Host ""
    }
  } catch { }

  # Cap'n: hard-stop BEFORE winget/git/zip/npm touch the install folder.
  Stop-ShopDesktopProcesses

  # Node is required (npm install + electron). Git is optional.
  Ensure-Cmd -Name "npm" -WingetId "OpenJS.NodeJS.LTS" -HintUrl "https://nodejs.org" | Out-Null
  Ensure-Cmd -Name "git" -WingetId "Git.Git" -HintUrl "https://git-scm.com" -Optional | Out-Null

  Stop-ShopDesktopProcesses

  $synced = $false
  if (Test-Path (Join-Path $Target ".git")) {
    $synced = Try-GitUpdate
  } elseif (-not (Test-Path -LiteralPath $Target)) {
    $synced = Try-GitClone
  }

  if (-not $synced) {
    Sync-FromZipball
  }

  Stop-ShopDesktopProcesses
  Write-Step "npm install (this can take several minutes)..."
  Invoke-NpmInstall -WorkDir $Target

  Write-Step "Creating shortcuts and auto-update task..."
  $installScript = Join-Path $Target "scripts\install-windows.ps1"
  $install = Start-Process -FilePath "powershell.exe" -ArgumentList @(
    "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $installScript
  ) -WorkingDirectory $Target -Wait -PassThru -NoNewWindow
  if ($install.ExitCode -ne 0) { throw "install-windows.ps1 failed (exit $($install.ExitCode))" }

  $startMenuTools = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Black Forest Automotive\Black Forest Tools.lnk"
  $desktopTools = Join-Path ([Environment]::GetFolderPath("Desktop")) "Black Forest Tools.lnk"
  if (-not (Test-Path -LiteralPath $startMenuTools)) {
    throw "Start Menu shortcut missing after install: $startMenuTools"
  }
  if (-not (Test-Path -LiteralPath $desktopTools)) {
    Write-Host "Note: Desktop shortcut missing ($desktopTools). Start Menu shortcut is present."
  }

  Write-Host ""
  Write-Host "Setup finished."
  Write-Host "  App name: Black Forest Tools"
  Write-Host "  Widget:   Black Forest Shop Widget"
  Write-Host "  Start:    All apps -> Black Forest Automotive -> Black Forest Tools"
  Write-Host "  Desktop:  Black Forest Tools"
  Write-Host "  Search:   Black Forest Tools (or Black Forest)"
  Write-Host "  Folder:   $Target"
  Write-Host "  Updates:  run Setup again anytime (no git required), or task BlackForestShopDesktopUpdate when git works"
  Write-Host "  Login:    Startup folder + Run key (BlackForestTools)"
  Write-Host "  Disable login start: scripts\disable-tools-autostart.ps1"
  Write-Host ""

  # Open the Start Menu folder so Cap'n can see the exact shortcut names.
  $startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Black Forest Automotive"
  if (Test-Path -LiteralPath $startMenuDir) {
    try {
      Start-Process -FilePath "explorer.exe" -ArgumentList $startMenuDir
    } catch { }
  }

  Write-Host "Launching Black Forest Tools..."
  $launchTools = Join-Path $Target "scripts\launch-tools.vbs"
  $electronExe = Join-Path $Target "node_modules\electron\dist\electron.exe"
  $launched = $false
  if ((Test-Path $launchTools) -and (Test-Path (Join-Path $env:SystemRoot "System32\wscript.exe"))) {
    # Prefer VBS so Setup honors prefer-tauri when that beta marker is set.
    try {
      $p = Start-Process -FilePath "wscript.exe" -ArgumentList @("//nologo", $launchTools) -WorkingDirectory $Target -PassThru
      if ($p) { $launched = $true }
    } catch {
      Write-Host "VBS launch failed: $($_.Exception.Message)"
    }
  }
  if (-not $launched -and (Test-Path $electronExe)) {
    try {
      $p = Start-Process -FilePath $electronExe -ArgumentList @($Target) -WorkingDirectory $Target -PassThru
      if ($p) { $launched = $true }
    } catch {
      Write-Host "electron.exe launch failed: $($_.Exception.Message)"
    }
  }
  if (-not $launched) {
    $npmCmd = (Get-Command npm.cmd -ErrorAction SilentlyContinue)
    if (-not $npmCmd) { $npmCmd = Get-Command npm -ErrorAction SilentlyContinue }
    if ($npmCmd) {
      Start-Process -FilePath $npmCmd.Source -ArgumentList @("start") -WorkingDirectory $Target
      $launched = $true
    }
  }
  if ($launched) {
    Write-Host "Tools should open in a moment. If not, double-click Desktop -> Black Forest Tools."
  } else {
    Write-Host "Could not auto-launch. Open Desktop -> Black Forest Tools, or All apps -> Black Forest Automotive."
  }
} catch {
  $SetupFailed = $true
  Write-Host ""
  Write-Host "SETUP FAILED: $($_.Exception.Message)"
  Write-Host "Nothing after the zip bar means install did not finish - read the error above."
  Write-Host "Folder (if any): $Target"
  Write-Host "Then run Setup again (desk user, not Run as administrator)."
} finally {
  Wait-SetupClose
}

if ($SetupFailed) { exit 1 }
exit 0
