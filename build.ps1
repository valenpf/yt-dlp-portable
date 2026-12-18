# Windows PowerShell 5.1
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$compiler = Join-Path ([Runtime.InteropServices.RuntimeEnvironment]::GetRuntimeDirectory()) 'csc.exe'
$automation = [System.Management.Automation.PowerShell].Assembly.Location
$null = [IO.Directory]::CreateDirectory("$PSScriptRoot\dist")
& $compiler /nologo /target:winexe /platform:x64 /out:dist\YT-DLP-Portable.exe /reference:System.Windows.Forms.dll "/reference:$automation" "/resource:src\app.ps1,app.ps1" src\Launcher.cs
if ($LASTEXITCODE) { throw 'Error de compilacion' }
