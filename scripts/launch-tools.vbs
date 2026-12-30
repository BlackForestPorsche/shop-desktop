' Launch Black Forest Tools from a git checkout without flashing a console.
' Shortcuts should target electron.exe with an absolute app path (install-windows.ps1).
' This VBS is for login autostart, Update relaunch, and prefer-tauri hop.
' Electron with no app path opens the default Electron welcome page instead of the shop.
' Prefer-Tauri: Settings → Beta: Tauri (Rust) Tools shell writes prefer-tauri-shell
' under %LOCALAPPDATA%\blackforest-tools. When set, launch the installed Tauri app; the
' downloaded Setup only runs when the app is missing or older than the download.
' Without either, fall back to Electron (shipping default).
Option Explicit
Dim sh, fso, root, electron, cmd, i, pendingNpm, npmCmd, rc
Dim localAppData, preferMarker, tauriSetup, preferTauri, tauriDir, tauriExe
Set sh = CreateObject("WScript.Shell")
Set fso = CreateObject("Scripting.FileSystemObject")
root = fso.GetAbsolutePathName(fso.GetParentFolderName(WScript.ScriptFullName) & "\..")

localAppData = sh.ExpandEnvironmentStrings("%LOCALAPPDATA%")
preferMarker = localAppData & "\blackforest-tools\prefer-tauri-shell"
tauriSetup = localAppData & "\blackforest-tools\tauri-hop\Black.Forest.Tools-Tauri-Setup.exe"
preferTauri = (UCase(Trim(sh.ExpandEnvironmentStrings("%BF_PREFER_TAURI%"))) = "1") Or fso.FileExists(preferMarker)

If preferTauri Then
  tauriDir = TauriInstallDir()
  tauriExe = tauriDir & "\blackforest-tools-tauri.exe"
  If fso.FileExists(tauriExe) And Not SetupIsNewer(tauriSetup, tauriDir & "\uninstall.exe") Then
    sh.CurrentDirectory = tauriDir
    cmd = """" & tauriExe & """"
    For i = 0 To WScript.Arguments.Count - 1
      cmd = cmd & " " & QuoteArg(WScript.Arguments(i))
    Next
    sh.Run cmd, 1, False
    WScript.Quit 0
  End If
End If

If preferTauri And fso.FileExists(tauriSetup) Then
  sh.CurrentDirectory = fso.GetParentFolderName(tauriSetup)
  sh.Run """" & tauriSetup & """", 1, False
  WScript.Quit 0
End If

' After Update and restart: git pull already ran inside Electron; npm install waits
' until Tools has quit so electron.exe is not "in use".
pendingNpm = root & "\.bf-pending-npm"
If fso.FileExists(pendingNpm) Then
  sh.CurrentDirectory = root
  rc = sh.Run("cmd.exe /c npm install", 0, True)
  If rc <> 0 Then
    sh.Popup "Could not finish the desktop app update (npm install)." & vbCrLf & vbCrLf & _
      "From " & root & " run:" & vbCrLf & "  npm install" & vbCrLf & _
      "Or re-run Black.Forest.Tools-Setup.exe.", 0, "Black Forest Tools", 48
    WScript.Quit 1
  End If
  On Error Resume Next
  fso.DeleteFile pendingNpm, True
  On Error GoTo 0
End If

electron = root & "\node_modules\electron\dist\electron.exe"
If Not fso.FileExists(electron) Then
  sh.Popup "Black Forest Tools is not ready yet." & vbCrLf & vbCrLf & _
    "From " & root & " run:" & vbCrLf & "  npm install" & vbCrLf & _
    "Or re-run Black.Forest.Tools-Setup.exe.", 0, "Black Forest Tools", 48
  WScript.Quit 1
End If
If Not fso.FileExists(root & "\package.json") Then
  sh.Popup "Missing package.json in:" & vbCrLf & root, 0, "Black Forest Tools", 16
  WScript.Quit 1
End If
sh.CurrentDirectory = root
' Absolute app path (not ".") so a lost WorkingDirectory never opens Electron welcome.
cmd = """" & electron & """ """ & root & """"
For i = 0 To WScript.Arguments.Count - 1
  cmd = cmd & " " & QuoteArg(WScript.Arguments(i))
Next
sh.Run cmd, 1, False

' Setup asks where to install and writes that folder, in quotes, to the uninstall key.
Function TauriInstallDir()
  Dim found
  found = ""
  On Error Resume Next
  found = sh.RegRead("HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Black Forest Tools\InstallLocation")
  On Error GoTo 0
  found = Replace(found, """", "")
  If found = "" Or Not fso.FileExists(found & "\blackforest-tools-tauri.exe") Then
    found = localAppData & "\Black Forest Tools"
  End If
  TauriInstallDir = found
End Function

' uninstall.exe is written while Setup runs, so its date is the install date. The date of
' the app itself is the day it was built.
Function SetupIsNewer(setupFile, installedFile)
  SetupIsNewer = False
  If fso.FileExists(setupFile) And fso.FileExists(installedFile) Then
    SetupIsNewer = fso.GetFile(setupFile).DateLastModified > fso.GetFile(installedFile).DateLastModified
  End If
End Function

Function QuoteArg(value)
  Dim s
  s = CStr(value)
  If InStr(s, " ") > 0 Or InStr(s, """") > 0 Then
    QuoteArg = """" & Replace(s, """", """""") & """"
  Else
    QuoteArg = s
  End If
End Function
