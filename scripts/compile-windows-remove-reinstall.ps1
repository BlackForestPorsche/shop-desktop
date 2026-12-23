# Compile scripts/remove-reinstall-windows.ps1 into
# dist/Black.Forest.Tools-Remove-Reinstall.exe (same csc pattern as Setup).
$ErrorActionPreference = "Stop"

$Root = Resolve-Path (Join-Path $PSScriptRoot "..")
$ScriptPath = Join-Path $Root "scripts\remove-reinstall-windows.ps1"
$OutDir = Join-Path $Root "dist"
$OutExe = Join-Path $OutDir "Black.Forest.Tools-Remove-Reinstall.exe"
$Version = "1.0.0.0"
if (Test-Path (Join-Path $Root "package.json")) {
  $pkg = Get-Content (Join-Path $Root "package.json") -Raw | ConvertFrom-Json
  if ($pkg.version -match '^(\d+)\.(\d+)\.(\d+)') {
    $Version = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
  }
}

if (-not (Test-Path $ScriptPath)) {
  throw "Missing $ScriptPath"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

$scriptText = Get-Content -Raw -Path $ScriptPath
$b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($scriptText))

$cs = @"
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Text;

[assembly: AssemblyTitle("Black Forest Tools Remove and Reinstall")]
[assembly: AssemblyProduct("Black Forest Tools Remove and Reinstall")]
[assembly: AssemblyCompany("Black Forest Automotive")]
[assembly: AssemblyVersion("$Version")]
[assembly: AssemblyFileVersion("$Version")]

internal static class Program {
  private const string ScriptB64 = "$b64";

  private static int Main() {
    Console.WriteLine("Black Forest Tools - Remove and reinstall");
    string tempPs1 = Path.Combine(Path.GetTempPath(), "BlackForestTools-RemoveReinstall-" + Guid.NewGuid().ToString("n") + ".ps1");
    try {
      File.WriteAllText(tempPs1, Encoding.UTF8.GetString(Convert.FromBase64String(ScriptB64)), new UTF8Encoding(true));
      var psi = new ProcessStartInfo {
        // Full path: a powershell.exe next to this program (Downloads) must not run instead.
        FileName = Path.Combine(Environment.SystemDirectory, @"WindowsPowerShell\v1.0\powershell.exe"),
        Arguments = "-NoProfile -ExecutionPolicy Bypass -File \"" + tempPs1 + "\"",
        UseShellExecute = false,
      };
      using (var p = Process.Start(psi)) {
        if (p == null) {
          Console.Error.WriteLine("Could not start PowerShell.");
          return 1;
        }
        p.WaitForExit();
        int code = p.ExitCode;
        if (code != 0) {
          Console.Error.WriteLine("Remove-reinstall script exited with code " + code + ".");
          Console.WriteLine("Press Enter to close.");
          try { Console.ReadLine(); } catch { System.Threading.Thread.Sleep(12000); }
        }
        return code;
      }
    } catch (Exception ex) {
      Console.Error.WriteLine(ex.Message);
      Console.WriteLine("Press Enter to close.");
      try { Console.ReadLine(); } catch { System.Threading.Thread.Sleep(12000); }
      return 1;
    } finally {
      try { if (File.Exists(tempPs1)) File.Delete(tempPs1); } catch { }
    }
  }
}
"@

$csPath = Join-Path $OutDir "BlackForestTools-Remove-Reinstall.cs"
Set-Content -Path $csPath -Value $cs -Encoding UTF8

$csc = Get-ChildItem "$env:WINDIR\Microsoft.NET\Framework64\v4*\csc.exe" -ErrorAction SilentlyContinue |
  Sort-Object FullName -Descending | Select-Object -First 1
if ($csc) {
  & $csc.FullName /nologo /target:exe /out:$OutExe $csPath
  if ($LASTEXITCODE -ne 0) { throw "csc failed" }
} else {
  Add-Type -TypeDefinition (Get-Content -Raw $csPath) -OutputAssembly $OutExe -OutputType ConsoleApplication
}
if (-not (Test-Path $OutExe)) {
  throw "Failed to compile $OutExe"
}
Write-Host "Compiled remove-reinstall: $OutExe ($((Get-Item $OutExe).Length) bytes)"
