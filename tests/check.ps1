$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$first = Join-Path $root 'portable & 1'
$second = Join-Path $root ('m' + [char]0xE1 + 's espacio')
$null = [IO.Directory]::CreateDirectory($first)
try {
    Copy-Item "$PSScriptRoot\..\dist\YT-DLP-Portable.exe" $first
    function Check-Launch($dir) {
        $process = Start-Process -FilePath "$dir\YT-DLP-Portable.exe" -ArgumentList '--self-test' -PassThru
        if (!$process.WaitForExit(30000)) { $process.Kill(); throw 'Timeout' }
        if ($process.ExitCode -ne 0) { throw "Fallo al iniciar desde $dir" }
        if (!(Test-Path -LiteralPath "$dir\YT-DLP Portable Data\Downloads")) { throw 'Falta Downloads' }
    }
    Check-Launch $first
    Move-Item -LiteralPath $first -Destination $second
    Check-Launch $second
    if (Test-Path -LiteralPath $first) { throw 'Se reutilizo la ruta vieja' }

    . "$PSScriptRoot\..\src\app.ps1" -DataDir "$second\YT-DLP Portable Data" -SelfTest $true
    if ((Get-RelativeOutput $DownloadsDir) -ne 'Downloads') { throw 'Ruta interna' }
    if (Get-RelativeOutput $root) { throw 'Ruta externa' }
    $options = Get-CommonArgs $true
    if (!$options.Contains('--no-cache-dir') -or $options.Contains('--cookies')) { throw 'Opciones' }
    $sample = 'https://example.org/?a=1&b=2%20'
    $options.Clear()
    foreach ($item in @('-NoProfile','-Command','[Console]::WriteLine($env:TEST_URL)')) {
        $options.Add($item)
    }
    $env:TEST_URL = $sample
    $result = Run-Capture "$PSHOME\powershell.exe" $options
    if ($result.Stdout.Trim() -ne $sample) { throw 'Salida de proceso' }
    Populate-Formats ([pscustomobject]@{formats=@(
        [pscustomobject]@{format_id='v';vcodec='avc1';acodec='none';height=720;ext='mp4'}
        [pscustomobject]@{format_id='a';vcodec='none';acodec='opus';abr=128;ext='webm'}
    )})
    if ($cmbVideoFormat.Items.Count -ne 1 -or $cmbAudioFormat.Items.Count -ne 1) { throw 'Formatos' }
    $rbAudio.Checked = $true
    $cmbAudioOutput.SelectedIndex = $cmbAudioOutput.Items.Count - 1
    if ($lblOutputExt.Text -notlike '*.webm') { throw 'Extension original' }
    Save-Settings
    if ((Get-Content -LiteralPath $SettingsPath -Raw) -match 'cookies|[A-Za-z]:') { throw 'Datos locales' }
    $form.Dispose()
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
