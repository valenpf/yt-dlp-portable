# YT-DLP Portable UI
# Windows PowerShell 5.1+, Windows 10/11
# No requiere instalación de Python.

param([string]$DataDir = "$PSScriptRoot\YT-DLP Portable Data", [bool]$SelfTest = $false)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.IO.Compression.FileSystem

[System.Windows.Forms.Application]::EnableVisualStyles()

$script:AppDir = $DataDir
$script:ToolsDir = Join-Path $script:AppDir "tools"
$script:DownloadsDir = Join-Path $script:AppDir "Downloads"
$script:SettingsPath = Join-Path $script:AppDir "settings.json"
$script:YtDlp = Join-Path $script:ToolsDir "yt-dlp.exe"
$script:Ffmpeg = Join-Path $script:ToolsDir "ffmpeg.exe"
$script:Deno = Join-Path $script:ToolsDir "deno.exe"
$script:VideoMap = @{}
$script:AudioMap = @{}
$script:DownloadProcess = $null
$script:Probe = Join-Path $script:ToolsDir 'ffprobe.exe'
$env:DENO_DIR = Join-Path $DataDir 'deno-cache'
$env:DENO_NO_UPDATE_CHECK = '1'
$null = [IO.Directory]::CreateDirectory($script:ToolsDir)
$null = [IO.Directory]::CreateDirectory($script:DownloadsDir)

function Show-Error([string]$message) {
    [System.Windows.Forms.MessageBox]::Show(
        $message,
        "YT-DLP Portable",
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Error
    ) | Out-Null
}

function Show-Info([string]$message) {
    [System.Windows.Forms.MessageBox]::Show(
        $message,
        "YT-DLP Portable",
        [System.Windows.Forms.MessageBoxButtons]::OK,
        [System.Windows.Forms.MessageBoxIcon]::Information
    ) | Out-Null
}

function Format-Bytes($bytes) {
    if ($null -eq $bytes -or [double]$bytes -le 0) { return "?" }
    $n = [double]$bytes
    if ($n -ge 1GB) { return ("{0:N2} GB" -f ($n / 1GB)) }
    if ($n -ge 1MB) { return ("{0:N1} MB" -f ($n / 1MB)) }
    if ($n -ge 1KB) { return ("{0:N0} KB" -f ($n / 1KB)) }
    return ("{0:N0} B" -f $n)
}

function Quote-WindowsArg([string]$arg) {
    if ($null -eq $arg) { return '""' }
    if ($arg.Length -eq 0) { return '""' }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append('"')
    $backslashes = 0

    foreach ($ch in $arg.ToCharArray()) {
        if ($ch -eq '\') {
            $backslashes++
            continue
        }

        if ($ch -eq '"') {
            [void]$sb.Append(('\' * ($backslashes * 2 + 1)))
            [void]$sb.Append('"')
            $backslashes = 0
            continue
        }

        if ($backslashes -gt 0) {
            [void]$sb.Append(('\' * $backslashes))
            $backslashes = 0
        }
        [void]$sb.Append($ch)
    }

    if ($backslashes -gt 0) {
        [void]$sb.Append(('\' * ($backslashes * 2)))
    }
    [void]$sb.Append('"')
    return $sb.ToString()
}

function Get-CookieArgs {
    $argList = New-Object System.Collections.Generic.List[string]
    $mode = [string]$cmbCookies.SelectedItem

    if ($mode -eq "cookies.txt") {
        $path = $txtCookieFile.Text.Trim()
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            throw "Seleccionaste cookies.txt pero el archivo no existe."
        }

        $first = ""
        try {
            $first = [System.IO.File]::ReadLines($path) | Select-Object -First 1
            if ($null -ne $first) { $first = $first.TrimStart([char]0xFEFF) }
        } catch {}

        if ($first -notmatch '^# (Netscape HTTP Cookie File|HTTP Cookie File)') {
            $result = [System.Windows.Forms.MessageBox]::Show(
                "El archivo no parece estar en formato Netscape cookies.txt.`r`n`r`nyt-dlp requiere ese formato. ¿Querés usarlo de todos modos?",
                "Cookies",
                [System.Windows.Forms.MessageBoxButtons]::YesNo,
                [System.Windows.Forms.MessageBoxIcon]::Warning
            )
            if ($result -ne [System.Windows.Forms.DialogResult]::Yes) {
                throw "Operación cancelada por formato de cookies."
            }
        }
        $argList.Add("--cookies")
        $argList.Add($path)
    } elseif ($mode -and $mode -ne "Sin cookies") {
        $browser = $mode.ToLowerInvariant()
        $argList.Add("--cookies-from-browser")
        $argList.Add($browser)
    }

    return $argList
}

function Get-CommonArgs([bool]$forAnalysis) {
    $argList = New-Object System.Collections.Generic.List[string]
    $argList.Add("--ignore-config")
    $argList.Add("--no-plugin-dirs")
    $argList.Add("--no-cache-dir")
    $argList.Add("--no-remote-components")
    $argList.Add("--no-playlist")
    $argList.Add("--windows-filenames")
    $argList.Add("--encoding")
    $argList.Add("utf-8")

    if (Test-Path -LiteralPath $script:Deno) {
        $argList.Add("--js-runtimes")
        $argList.Add("deno:$script:Deno")
    }

    if (-not $forAnalysis -and (Test-Path -LiteralPath $script:Ffmpeg)) {
        $argList.Add("--ffmpeg-location")
        $argList.Add($script:ToolsDir)
    }

    foreach ($a in (Get-CookieArgs)) { $argList.Add($a) }
    return ,$argList
}

function Start-Tool([string]$exe, [System.Collections.Generic.List[string]]$argList) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exe
    $parts = @()
    foreach ($a in $argList) { $parts += (Quote-WindowsArg ([string]$a)) }
    $psi.Arguments = ($parts -join " ")
    $psi.WorkingDirectory = $script:AppDir
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true

    $psi.StandardOutputEncoding = [Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [Text.Encoding]::UTF8
    $p = New-Object System.Diagnostics.Process
    $p.StartInfo = $psi
    [void]$p.Start()

    return $p
}

function Run-Capture($exe, $argList) {
    $p = Start-Tool $exe $argList
    $stdoutTask = $p.StandardOutput.ReadToEndAsync()
    $stderrTask = $p.StandardError.ReadToEndAsync()
    $p.WaitForExit()
    $stdout = $stdoutTask.Result
    $stderr = $stderrTask.Result

    $code = $p.ExitCode
    $p.Dispose()
    return [PSCustomObject]@{
        ExitCode = $code
        Stdout = $stdout
        Stderr = $stderr
    }
}


function Download-FileWithProgress([string]$url, [string]$dest, [string]$what, $progressBar, $statusLabel) {
    $statusLabel.Text = "Descargando $what..."
    $progressBar.Style = "Continuous"
    $progressBar.Value = 0
    [System.Windows.Forms.Application]::DoEvents()

    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $request = [System.Net.HttpWebRequest]::Create($url)
    $request.AllowAutoRedirect = $true
    $request.UserAgent = "YT-DLP-Portable-UI/2.0"
    $response = $request.GetResponse()

    try {
        $total = [long]$response.ContentLength
        $stream = $response.GetResponseStream()
        $output = New-Object System.IO.FileStream($dest, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
        try {
            $buffer = New-Object byte[] (1024 * 1024)
            $done = [long]0
            while (($read = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                $output.Write($buffer, 0, $read)
                $done += $read
                if ($total -gt 0) {
                    $pct = [int][Math]::Floor(($done * 100.0) / $total)
                    $progressBar.Value = [Math]::Max(0, [Math]::Min(100, $pct))
                    $statusLabel.Text = "Descargando $what... $pct%"
                } else {
                    $statusLabel.Text = "Descargando $what... " + (Format-Bytes $done)
                }
                [System.Windows.Forms.Application]::DoEvents()
            }
        } finally {
            if ($output) { $output.Dispose() }
            if ($stream) { $stream.Dispose() }
        }
    } finally {
        $response.Dispose()
    }
}

function Install-Tools([bool]$force) {
    $needYt = -not (Test-Path -LiteralPath $script:YtDlp)
    $needFfmpeg = -not (Test-Path -LiteralPath $script:Ffmpeg) -or -not (Test-Path -LiteralPath $script:Probe)
    $needDeno = -not (Test-Path -LiteralPath $script:Deno)

    if (-not $force -and -not ($needYt -or $needFfmpeg -or $needDeno)) {
        return $true
    }

    if ($force) {
        $question = "Se descargarán las versiones actuales de yt-dlp, FFmpeg y Deno y se reemplazarán las copias locales.`r`n`r`n¿Continuar?"
        $caption = "Actualizar herramientas"
    } else {
        $question = "Es la primera ejecución y faltan herramientas necesarias.`r`n`r`nSe descargarán yt-dlp, FFmpeg y Deno desde las fuentes configuradas. FFmpeg es la descarga más grande y el total puede superar 200 MB.`r`n`r`nLos archivos quedarán en:`r`n$script:ToolsDir`r`n`r`n¿Continuar?"
        $caption = "Preparación inicial"
    }

    $answer = [System.Windows.Forms.MessageBox]::Show(
        $question,
        $caption,
        [System.Windows.Forms.MessageBoxButtons]::YesNo,
        [System.Windows.Forms.MessageBoxIcon]::Information
    )
    if ($answer -ne [System.Windows.Forms.DialogResult]::Yes) {
        return $false
    }

    $setup = New-Object System.Windows.Forms.Form
    $setup.Text = "Preparando YT-DLP Portable"
    $setup.StartPosition = "CenterScreen"
    $setup.Size = New-Object System.Drawing.Size(620, 175)
    $setup.FormBorderStyle = "FixedDialog"
    $setup.MaximizeBox = $false
    $setup.MinimizeBox = $false
    $setup.ControlBox = $false
    $setup.TopMost = $true

    $setupStatus = New-Object System.Windows.Forms.Label
    $setupStatus.Location = New-Object System.Drawing.Point(18, 20)
    $setupStatus.Size = New-Object System.Drawing.Size(565, 25)
    $setupStatus.Text = "Preparando..."

    $setupProgress = New-Object System.Windows.Forms.ProgressBar
    $setupProgress.Location = New-Object System.Drawing.Point(18, 52)
    $setupProgress.Size = New-Object System.Drawing.Size(565, 24)
    $setupProgress.Minimum = 0
    $setupProgress.Maximum = 100

    $setupNote = New-Object System.Windows.Forms.Label
    $setupNote.Location = New-Object System.Drawing.Point(18, 88)
    $setupNote.Size = New-Object System.Drawing.Size(565, 35)
    $setupNote.Text = "No cierres la aplicación durante la descarga y extracción."
    $setupNote.ForeColor = [System.Drawing.Color]::DimGray

    $setup.Controls.AddRange(@($setupStatus, $setupProgress, $setupNote))
    $setup.Show()
    [System.Windows.Forms.Application]::DoEvents()

    $tempDir = Join-Path $DataDir ([guid]::NewGuid().ToString())
    try {
        $null = [IO.Directory]::CreateDirectory($tempDir)
        $packages = @(
            @{ Repo='yt-dlp/yt-dlp'; Release='latest'; File='yt-dlp.exe'; Names=@('yt-dlp.exe') }
            @{ Repo='denoland/deno'; Release='latest'; File='deno-x86_64-pc-windows-msvc.zip'; Names=@('deno.exe') }
            @{ Repo='FFmpeg-Builds/FFmpeg-Builds'; Release='tags/latest'; File='ffmpeg-master-latest-win64-gpl.zip'; Names=@('ffmpeg.exe','ffprobe.exe') }
        )
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        foreach ($pkg in $packages) {
            $setupStatus.Text = "Consultando $($pkg.Repo)..."
            [System.Windows.Forms.Application]::DoEvents()
            $api = "https://api.github.com/repos/$($pkg.Repo)/releases/$($pkg.Release)"
            $release = Invoke-RestMethod -Uri $api -TimeoutSec 40 -UserAgent 'YT-DLP-Portable'
            $asset = $release.assets | Where-Object { $_.name -eq $pkg.File }
            if (!$asset -or $asset.digest -notmatch '^sha256:[0-9a-f]{64}$') {
                throw "Falta el archivo o su SHA-256 en GitHub ($($pkg.File))."
            }
            $file = Join-Path $tempDir $pkg.File
            Download-FileWithProgress $asset.browser_download_url $file $pkg.File $setupProgress $setupStatus
            $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            if ("sha256:$hash" -ne $asset.digest) { throw "SHA-256 incorrecto ($($pkg.File))." }
            if ($file.EndsWith('.zip')) {
                $setupStatus.Text = "Extrayendo $($pkg.File)..."
                [System.Windows.Forms.Application]::DoEvents()
                $zip = [IO.Compression.ZipFile]::OpenRead($file)
                try {
                    foreach ($name in $pkg.Names) {
                        $entry = $zip.Entries | Where-Object { $_.Name -eq $name }
                        if (!$entry) { throw "Falta $name en el ZIP." }
                        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $tempDir $name))
                    }
                } finally { $zip.Dispose() }
            }
        }
        # Reemplazar solo después de verificar los tres paquetes.
        foreach ($pkg in $packages) {
            foreach ($name in $pkg.Names) {
                $dest = Join-Path $ToolsDir $name
                $source = Join-Path $tempDir $name
                if ([IO.File]::Exists($dest)) { [IO.File]::Replace($source, $dest, "$source.bak") }
                else { [IO.File]::Move($source, $dest) }
            }
        }
        $setup.Close()
        Update-ToolsStatus
        if ($force) {
            Show-Info "Herramientas actualizadas."
        }
        return $true
    } catch {
        $setup.Close()
        Show-Error ("No se pudieron preparar las herramientas.`r`n`r`n" + $_.Exception.Message)
        return $false
    } finally {
        Remove-Item -LiteralPath $tempDir -Force -Recurse -ErrorAction SilentlyContinue
    }
}

function Update-ToolsStatus {
    $missing = @()
    if (-not (Test-Path -LiteralPath $script:YtDlp)) { $missing += "yt-dlp" }
    if (-not (Test-Path -LiteralPath $script:Ffmpeg)) { $missing += "ffmpeg" }
    if (-not (Test-Path -LiteralPath $script:Deno)) { $missing += "deno" }

    if (-not (Test-Path -LiteralPath $script:Probe)) { $missing += "ffprobe" }
    if ($missing.Count -eq 0) {
        $lblTools.Text = "Herramientas: listas"
        $lblTools.ForeColor = [System.Drawing.Color]::DarkGreen
    } else {
        $lblTools.Text = "Faltan: " + ($missing -join ", ")
        $lblTools.ForeColor = [System.Drawing.Color]::Firebrick
    }
}

function Update-ModeUI {
    $isVideo = $rbVideo.Checked
    $cmbVideoFormat.Enabled = $isVideo
    $cmbVideoContainer.Enabled = $isVideo
    $cmbAudioFormat.Enabled = -not $isVideo
    $cmbAudioOutput.Enabled = -not $isVideo
    Update-OutputLabel
}

function Update-OutputLabel {
    if ($rbVideo.Checked) {
        if ($cmbVideoContainer.SelectedIndex -ge 0) {
            $target = [string]$cmbVideoContainer.SelectedItem
            if ($target -match '\.(mp4|mkv|webm)') {
                $lblOutputExt.Text = "Salida final: .$($Matches[1])"
            }
        }
    } else {
        $out = [string]$cmbAudioOutput.SelectedItem
        if ($out -eq "Original (sin convertir)") {
            $selected = [string]$cmbAudioFormat.SelectedItem
            if ($selected -and $script:AudioMap.ContainsKey($selected)) {
                $ext = [string]$script:AudioMap[$selected].ext
                if ($ext) { $lblOutputExt.Text = "Salida final: .$ext" }
                else { $lblOutputExt.Text = "Salida final: extensión fuente" }
            } else {
                $lblOutputExt.Text = "Salida final: extensión fuente"
            }
        } elseif ($out -match '\.(mp3|m4a|opus|flac|wav)') {
            $lblOutputExt.Text = "Salida final: .$($Matches[1])"
        }
    }
}

function Populate-Formats($info) {
    $script:VideoMap = @{}
    $script:AudioMap = @{}
    $cmbVideoFormat.Items.Clear()
    $cmbAudioFormat.Items.Clear()

    $videoRows = @()
    $audioRows = @()

    foreach ($f in $info.formats) {
        $vcodec = [string]$f.vcodec
        $acodec = [string]$f.acodec
        $ext = [string]$f.ext
        $formatId = [string]$f.format_id

        $sizeRaw = $null
        if ($null -ne $f.filesize) { $sizeRaw = $f.filesize }
        elseif ($null -ne $f.filesize_approx) { $sizeRaw = $f.filesize_approx }
        $sizeText = Format-Bytes $sizeRaw

        if ($vcodec -and $vcodec -ne "none" -and $null -ne $f.height) {
            $height = [int]$f.height
            $width = 0
            if ($null -ne $f.width) { $width = [int]$f.width }
            $fps = 0.0
            if ($null -ne $f.fps) { $fps = [double]$f.fps }
            $tbr = 0.0
            if ($null -ne $f.tbr) { $tbr = [double]$f.tbr }
            $hasAudio = ($acodec -and $acodec -ne "none")
            $audioText = if ($hasAudio) { "video+audio" } else { "solo video" }
            $fpsText = if ($fps -gt 0) { (" {0:g}fps" -f $fps) } else { "" }
            $rangeText = ""
            if ($f.dynamic_range -and [string]$f.dynamic_range -ne "SDR") {
                $rangeText = " | $($f.dynamic_range)"
            }
            $label = "$formatId | ${width}x${height}${fpsText} | .$ext | $vcodec | $audioText$rangeText | $sizeText"
            $videoRows += [PSCustomObject]@{
                Label = $label
                id = $formatId
                height = $height
                fps = $fps
                tbr = $tbr
                ext = $ext
                vcodec = $vcodec
                acodec = $acodec
                hasAudio = $hasAudio
            }
        }

        if ($acodec -and $acodec -ne "none" -and (-not $vcodec -or $vcodec -eq "none")) {
            $abr = 0.0
            if ($null -ne $f.abr) { $abr = [double]$f.abr }
            elseif ($null -ne $f.tbr) { $abr = [double]$f.tbr }
            $abrText = if ($abr -gt 0) { ("{0:N0} kbps" -f $abr) } else { "bitrate ?" }
            $kind = "solo audio"
            $label = "$formatId | $abrText | .$ext | $acodec | $kind | $sizeText"
            $audioRows += [PSCustomObject]@{
                Label = $label
                id = $formatId
                abr = $abr
                ext = $ext
                acodec = $acodec
                vcodec = $vcodec
            }
        }
    }

    $videoRows = $videoRows | Sort-Object `
        @{Expression={$_.height}; Descending=$true}, `
        @{Expression={$_.fps}; Descending=$true}, `
        @{Expression={$_.tbr}; Descending=$true}

    $audioRows = $audioRows | Sort-Object `
        @{Expression={$_.abr}; Descending=$true}, `
        @{Expression={$_.id}; Descending=$false}

    foreach ($row in $videoRows) {
        [void]$cmbVideoFormat.Items.Add($row.Label)
        $script:VideoMap[$row.Label] = $row
    }
    foreach ($row in $audioRows) {
        [void]$cmbAudioFormat.Items.Add($row.Label)
        $script:AudioMap[$row.Label] = $row
    }

    if ($cmbVideoFormat.Items.Count -gt 0) { $cmbVideoFormat.SelectedIndex = 0 }
    if ($cmbAudioFormat.Items.Count -gt 0) { $cmbAudioFormat.SelectedIndex = 0 }
    Update-OutputLabel
}

function Show-CookieHelp {
    $help = New-Object System.Windows.Forms.Form
    $help.Text = "Cookies para yt-dlp"
    $help.StartPosition = "CenterParent"
    $help.Size = New-Object System.Drawing.Size(720, 470)
    $help.FormBorderStyle = "FixedDialog"
    $help.MaximizeBox = $false
    $help.MinimizeBox = $false

    $text = New-Object System.Windows.Forms.TextBox
    $text.Multiline = $true
    $text.ReadOnly = $true
    $text.ScrollBars = "Vertical"
    $text.Location = New-Object System.Drawing.Point(18, 18)
    $text.Size = New-Object System.Drawing.Size(665, 330)
    $text.Font = New-Object System.Drawing.Font("Segoe UI", 10)
    $text.Text = @"
Podés usar cookies de dos formas:

1) Directamente desde el navegador
Elegí Firefox, Chrome, Edge, Brave, Vivaldi u Opera. La app usa --cookies-from-browser y no copia el archivo de cookies dentro de esta carpeta.

2) Con cookies.txt
Exportá las cookies del sitio en formato Netscape y elegí ese archivo en la interfaz.

Chrome / Chromium:
Usá "Get cookies.txt LOCALLY". No instales la extensión antigua llamada simplemente "Get cookies.txt": la documentación oficial de yt-dlp advierte que fue reportada como malware.

Firefox:
Podés usar la extensión "cookies.txt" de Lennon Hill.

Pasos:
- Iniciá sesión normalmente en el sitio.
- Abrí la página que querés descargar.
- Exportá en formato Netscape / cookies.txt.
- Volvé a la app, elegí "cookies.txt" y seleccioná el archivo.

Seguridad:
cookies.txt contiene credenciales de sesión. No lo publiques, no lo adjuntes a reportes y no lo subas a repositorios. yt-dlp puede actualizar el archivo. Exportá solo las cookies del sitio necesario.
"@

    $btnChrome = New-Object System.Windows.Forms.Button
    $btnChrome.Text = "Abrir extensión Chrome"
    $btnChrome.Location = New-Object System.Drawing.Point(18, 365)
    $btnChrome.Size = New-Object System.Drawing.Size(190, 34)
    $btnChrome.Add_Click({
        Start-Process "https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc"
    })

    $btnFirefox = New-Object System.Windows.Forms.Button
    $btnFirefox.Text = "Abrir extensión Firefox"
    $btnFirefox.Location = New-Object System.Drawing.Point(220, 365)
    $btnFirefox.Size = New-Object System.Drawing.Size(190, 34)
    $btnFirefox.Add_Click({
        Start-Process "https://addons.mozilla.org/firefox/addon/cookies-txt/"
    })

    $btnCloseHelp = New-Object System.Windows.Forms.Button
    $btnCloseHelp.Text = "Cerrar"
    $btnCloseHelp.Location = New-Object System.Drawing.Point(570, 365)
    $btnCloseHelp.Size = New-Object System.Drawing.Size(110, 34)
    $btnCloseHelp.Add_Click({ $help.Close() })

    $help.Controls.AddRange(@($text, $btnChrome, $btnFirefox, $btnCloseHelp))
    [void]$help.ShowDialog($form)
}

function Start-Download {
    if (-not (Test-Path -LiteralPath $script:YtDlp)) {
        Show-Error "Falta tools\yt-dlp.exe. Usá el botón Actualizar."
        return
    }

    $url = $txtUrl.Text.Trim()
    if ($url -notmatch '^https?://[^\s"]+$') {
        Show-Error "Pegá una URL HTTP o HTTPS válida."
        return
    }
    $outDir = $txtOutput.Text.Trim()
    if (-not $outDir) {
        Show-Error "Elegí una carpeta de salida."
        return
    }
    $null = [IO.Directory]::CreateDirectory($outDir)

    try {
        $argList = Get-CommonArgs $false
    } catch {
        Show-Error $_.Exception.Message
        return
    }

    $argList.Add("--newline")
    $argList.Add("--no-overwrites")
    $argList.Add("--progress")
    $argList.Add("-P")
    $argList.Add($outDir)
    $argList.Add("-o")
    $choice = if ($rbVideo.Checked) { $cmbVideoContainer.SelectedItem } else { $cmbAudioOutput.SelectedItem }
    $kind = [regex]::Match($choice, '\.([a-z0-9]+)').Groups[1].Value
    if (!$kind) {
        $kind = 'original'
    }
    $argList.Add("%(title).120s [%(id)s] [$kind-%(format_id)s].%(ext)s")

    if ($rbVideo.Checked) {
        $selected = [string]$cmbVideoFormat.SelectedItem
        if (-not $selected -or -not $script:VideoMap.ContainsKey($selected)) {
            Show-Error "Primero analizá el enlace y elegí una calidad de video."
            return
        }

        if (-not (Test-Path -LiteralPath $script:Ffmpeg)) {
            Show-Error "Falta ffmpeg. Es necesario para combinar audio/video y fijar el contenedor final."
            return
        }

        $fmt = $script:VideoMap[$selected]
        $selector = $fmt.id
        if (-not $fmt.hasAudio) {
            $selector = "$($fmt.id)+bestaudio"
        }
        $argList.Add("-f")
        $argList.Add($selector)

        $containerChoice = [string]$cmbVideoContainer.SelectedItem
        if ($containerChoice -match '\.(mp4|mkv|webm)') {
            $container = $Matches[1]
        } else {
            $container = "mp4"
        }

        $argList.Add("--merge-output-format")
        # Evitar mezclar códecs incompatibles directamente en WebM.
        $merge = if ($container -eq 'webm') { 'mkv' } else { $container }
        $argList.Add($merge)

        if ($container -eq "mkv") {
            $argList.Add("--remux-video")
            $argList.Add("mkv")
        } else {
            $argList.Add("--recode-video")
            $argList.Add($container)
        }
    } else {
        $selected = [string]$cmbAudioFormat.SelectedItem
        if (-not $selected -or -not $script:AudioMap.ContainsKey($selected)) {
            Show-Error "Primero analizá el enlace y elegí una calidad de audio."
            return
        }

        $fmt = $script:AudioMap[$selected]
        $argList.Add("-f")
        $argList.Add($fmt.id)

        $audioOut = [string]$cmbAudioOutput.SelectedItem
        if ($audioOut -ne "Original (sin convertir)") {
            if (-not (Test-Path -LiteralPath $script:Ffmpeg)) {
                Show-Error "Falta ffmpeg. Es necesario para convertir el audio."
                return
            }
            if ($audioOut -match '\.(mp3|m4a|opus|flac|wav)') {
                $target = $Matches[1]
                $argList.Add("-x")
                $argList.Add("--audio-format")
                $argList.Add($target)
                if ($target -notin @("flac", "wav")) {
                    $argList.Add("--audio-quality")
                    $argList.Add("0")
                }
            }
        }
    }

    $argList.Add("--")
    $argList.Add($url)

    $script:DownloadProcess = Start-Tool $script:YtDlp $argList
    $script:Readers = foreach ($reader in @($DownloadProcess.StandardOutput, $DownloadProcess.StandardError)) {
        @{ Stream = $reader; Pending = $reader.ReadLineAsync() }
    }
    $cmbVideoContainer.Enabled = $false
    $cmbAudioOutput.Enabled = $false
    $cmbVideoFormat.Enabled = $false
    $cmbAudioFormat.Enabled = $false
    $btnOutput.Enabled = $false
    $groupMode.Enabled = $false
    $txtUrl.Enabled = $false
    $groupCookies.Enabled = $false
    $btnDownload.Enabled = $false
    $btnCancel.Enabled = $true
    $btnAnalyze.Enabled = $false
    $progress.Value = 0
    $lblStatus.Text = "Descargando..."
    $txtLog.Clear()
    $timer.Start()
}

function Get-RelativeOutput([string]$path) {
    $base = [IO.Path]::GetFullPath($DataDir).TrimEnd('\') + '\'
    $full = [IO.Path]::GetFullPath($path)
    if ($full.StartsWith($base, [StringComparison]::OrdinalIgnoreCase)) {
        return $full.Substring($base.Length)
    }
}

function Save-Settings {
    $obj = [PSCustomObject]@{
        outputRelative = Get-RelativeOutput $txtOutput.Text
        videoContainer = [string]$cmbVideoContainer.SelectedItem
        audioOutput = [string]$cmbAudioOutput.SelectedItem
        mode = if ($rbVideo.Checked) { "video" } else { "audio" }
    }
    try {
        $obj | ConvertTo-Json | Set-Content -LiteralPath $script:SettingsPath -Encoding UTF8
    } catch {}
}

function Load-Settings {
    if (-not (Test-Path -LiteralPath $script:SettingsPath)) { return }
    try {
        $s = Get-Content -LiteralPath $script:SettingsPath -Raw | ConvertFrom-Json
        if ($s.outputRelative) {
            $candidate = Join-Path $DataDir $s.outputRelative
            if (Get-RelativeOutput $candidate) { $txtOutput.Text = $candidate }
        }
        if ($s.videoContainer) {
            $idx = $cmbVideoContainer.Items.IndexOf([string]$s.videoContainer)
            if ($idx -ge 0) { $cmbVideoContainer.SelectedIndex = $idx }
        }
        if ($s.audioOutput) {
            $idx = $cmbAudioOutput.Items.IndexOf([string]$s.audioOutput)
            if ($idx -ge 0) { $cmbAudioOutput.SelectedIndex = $idx }
        }
        if ($s.mode -eq "audio") { $rbAudio.Checked = $true } else { $rbVideo.Checked = $true }
    } catch {}
}

# ---------- UI ----------
$form = New-Object System.Windows.Forms.Form
$form.Text = "YT-DLP Portable"
$form.StartPosition = "CenterScreen"
$form.Size = New-Object System.Drawing.Size(1050, 790)
$form.MinimumSize = New-Object System.Drawing.Size(900, 720)
$form.Font = New-Object System.Drawing.Font("Segoe UI", 9)

$lblUrl = New-Object System.Windows.Forms.Label
$lblUrl.Text = "URL"
$lblUrl.Location = New-Object System.Drawing.Point(18, 20)
$lblUrl.AutoSize = $true

$txtUrl = New-Object System.Windows.Forms.TextBox
$txtUrl.Location = New-Object System.Drawing.Point(62, 16)
$txtUrl.Size = New-Object System.Drawing.Size(705, 26)
$txtUrl.Anchor = "Top,Left,Right"

$btnAnalyze = New-Object System.Windows.Forms.Button
$btnAnalyze.Text = "Analizar"
$btnAnalyze.Location = New-Object System.Drawing.Point(780, 14)
$btnAnalyze.Size = New-Object System.Drawing.Size(100, 30)
$btnAnalyze.Anchor = "Top,Right"

$btnTools = New-Object System.Windows.Forms.Button
$btnTools.Text = "Actualizar"
$btnTools.Location = New-Object System.Drawing.Point(890, 14)
$btnTools.Size = New-Object System.Drawing.Size(125, 30)
$btnTools.Anchor = "Top,Right"

$lblTitle = New-Object System.Windows.Forms.Label
$lblTitle.Text = "Sin analizar."
$lblTitle.Location = New-Object System.Drawing.Point(18, 52)
$lblTitle.Size = New-Object System.Drawing.Size(760, 22)
$lblTitle.AutoEllipsis = $true
$lblTitle.Anchor = "Top,Left,Right"

$lblTools = New-Object System.Windows.Forms.Label
$lblTools.Text = "Herramientas: ..."
$lblTools.Location = New-Object System.Drawing.Point(790, 52)
$lblTools.Size = New-Object System.Drawing.Size(225, 22)
$lblTools.TextAlign = "MiddleRight"
$lblTools.Anchor = "Top,Right"

$groupMode = New-Object System.Windows.Forms.GroupBox
$groupMode.Text = "Tipo"
$groupMode.Location = New-Object System.Drawing.Point(18, 82)
$groupMode.Size = New-Object System.Drawing.Size(250, 62)

$rbVideo = New-Object System.Windows.Forms.RadioButton
$rbVideo.Text = "Video"
$rbVideo.Location = New-Object System.Drawing.Point(18, 26)
$rbVideo.AutoSize = $true
$rbVideo.Checked = $true

$rbAudio = New-Object System.Windows.Forms.RadioButton
$rbAudio.Text = "Audio"
$rbAudio.Location = New-Object System.Drawing.Point(120, 26)
$rbAudio.AutoSize = $true

$groupMode.Controls.AddRange(@($rbVideo, $rbAudio))

$groupCookies = New-Object System.Windows.Forms.GroupBox
$groupCookies.Text = "Cookies"
$groupCookies.Location = New-Object System.Drawing.Point(280, 82)
$groupCookies.Size = New-Object System.Drawing.Size(735, 92)
$groupCookies.Anchor = "Top,Left,Right"

$cmbCookies = New-Object System.Windows.Forms.ComboBox
$cmbCookies.DropDownStyle = "DropDownList"
$cmbCookies.Location = New-Object System.Drawing.Point(14, 23)
$cmbCookies.Size = New-Object System.Drawing.Size(155, 25)
[void]$cmbCookies.Items.AddRange(@("Sin cookies", "Firefox", "Chrome", "Edge", "Brave", "Vivaldi", "Opera", "cookies.txt"))
$cmbCookies.SelectedIndex = 0

$txtCookieFile = New-Object System.Windows.Forms.TextBox
$txtCookieFile.Location = New-Object System.Drawing.Point(180, 23)
$txtCookieFile.Size = New-Object System.Drawing.Size(365, 25)
$txtCookieFile.Anchor = "Top,Left,Right"
$txtCookieFile.Enabled = $false

$btnCookieBrowse = New-Object System.Windows.Forms.Button
$btnCookieBrowse.Text = "Elegir..."
$btnCookieBrowse.Location = New-Object System.Drawing.Point(555, 21)
$btnCookieBrowse.Size = New-Object System.Drawing.Size(80, 28)
$btnCookieBrowse.Anchor = "Top,Right"
$btnCookieBrowse.Enabled = $false

$btnCookieHelp = New-Object System.Windows.Forms.Button
$btnCookieHelp.Text = "Ayuda"
$btnCookieHelp.Location = New-Object System.Drawing.Point(641, 21)
$btnCookieHelp.Size = New-Object System.Drawing.Size(82, 28)
$btnCookieHelp.Anchor = "Top,Right"

$lblCookieHint = New-Object System.Windows.Forms.Label
$lblCookieHint.Text = "Para sitios con sesión iniciada. yt-dlp puede modificar el archivo elegido."
$lblCookieHint.Location = New-Object System.Drawing.Point(14, 57)
$lblCookieHint.Size = New-Object System.Drawing.Size(700, 20)
$lblCookieHint.ForeColor = [System.Drawing.Color]::DimGray

$groupCookies.Controls.AddRange(@($cmbCookies, $txtCookieFile, $btnCookieBrowse, $btnCookieHelp, $lblCookieHint))

$lblVideoFormat = New-Object System.Windows.Forms.Label
$lblVideoFormat.Text = "Calidad/formato fuente de video"
$lblVideoFormat.Location = New-Object System.Drawing.Point(18, 190)
$lblVideoFormat.AutoSize = $true

$cmbVideoFormat = New-Object System.Windows.Forms.ComboBox
$cmbVideoFormat.DropDownStyle = "DropDownList"
$cmbVideoFormat.Location = New-Object System.Drawing.Point(18, 212)
$cmbVideoFormat.Size = New-Object System.Drawing.Size(997, 25)
$cmbVideoFormat.Anchor = "Top,Left,Right"
$cmbVideoFormat.DropDownWidth = 980

$lblVideoContainer = New-Object System.Windows.Forms.Label
$lblVideoContainer.Text = "Contenedor final"
$lblVideoContainer.Location = New-Object System.Drawing.Point(18, 248)
$lblVideoContainer.AutoSize = $true

$cmbVideoContainer = New-Object System.Windows.Forms.ComboBox
$cmbVideoContainer.DropDownStyle = "DropDownList"
$cmbVideoContainer.Location = New-Object System.Drawing.Point(130, 244)
$cmbVideoContainer.Size = New-Object System.Drawing.Size(320, 25)
[void]$cmbVideoContainer.Items.AddRange(@(
    "MP4 (.mp4, recodifica solo si hace falta)",
    "MKV (.mkv, máxima compatibilidad de codecs)",
    "WEBM (.webm, recodifica solo si hace falta)"
))
$cmbVideoContainer.SelectedIndex = 0

$lblAudioFormat = New-Object System.Windows.Forms.Label
$lblAudioFormat.Text = "Calidad/formato fuente de audio"
$lblAudioFormat.Location = New-Object System.Drawing.Point(18, 285)
$lblAudioFormat.AutoSize = $true

$cmbAudioFormat = New-Object System.Windows.Forms.ComboBox
$cmbAudioFormat.DropDownStyle = "DropDownList"
$cmbAudioFormat.Location = New-Object System.Drawing.Point(18, 307)
$cmbAudioFormat.Size = New-Object System.Drawing.Size(997, 25)
$cmbAudioFormat.Anchor = "Top,Left,Right"
$cmbAudioFormat.DropDownWidth = 980
$cmbAudioFormat.Enabled = $false

$lblAudioOutput = New-Object System.Windows.Forms.Label
$lblAudioOutput.Text = "Formato final"
$lblAudioOutput.Location = New-Object System.Drawing.Point(18, 343)
$lblAudioOutput.AutoSize = $true

$cmbAudioOutput = New-Object System.Windows.Forms.ComboBox
$cmbAudioOutput.DropDownStyle = "DropDownList"
$cmbAudioOutput.Location = New-Object System.Drawing.Point(130, 339)
$cmbAudioOutput.Size = New-Object System.Drawing.Size(320, 25)
[void]$cmbAudioOutput.Items.AddRange(@(
    "MP3 (.mp3)",
    "M4A (.m4a)",
    "Opus (.opus)",
    "FLAC (.flac)",
    "WAV (.wav)",
    "Original (sin convertir)"
))
$cmbAudioOutput.SelectedIndex = 0
$cmbAudioOutput.Enabled = $false

$lblAudioQualityHint = New-Object System.Windows.Forms.Label
$lblAudioQualityHint.Text = "La lista muestra el bitrate real de la fuente. Convertir a un bitrate mayor no crea calidad nueva."
$lblAudioQualityHint.Location = New-Object System.Drawing.Point(465, 343)
$lblAudioQualityHint.Size = New-Object System.Drawing.Size(550, 22)
$lblAudioQualityHint.ForeColor = [System.Drawing.Color]::DimGray
$lblAudioQualityHint.Anchor = "Top,Left,Right"

$lblOutput = New-Object System.Windows.Forms.Label
$lblOutput.Text = "Carpeta"
$lblOutput.Location = New-Object System.Drawing.Point(18, 386)
$lblOutput.AutoSize = $true

$txtOutput = New-Object System.Windows.Forms.TextBox
$txtOutput.Location = New-Object System.Drawing.Point(80, 382)
$txtOutput.Size = New-Object System.Drawing.Size(700, 25)
$txtOutput.Anchor = "Top,Left,Right"
$txtOutput.ReadOnly = $true
$txtOutput.Text = $script:DownloadsDir

$btnOutput = New-Object System.Windows.Forms.Button
$btnOutput.Text = "Elegir..."
$btnOutput.Location = New-Object System.Drawing.Point(790, 379)
$btnOutput.Size = New-Object System.Drawing.Size(90, 30)
$btnOutput.Anchor = "Top,Right"

$btnOpenOutput = New-Object System.Windows.Forms.Button
$btnOpenOutput.Text = "Abrir carpeta"
$btnOpenOutput.Location = New-Object System.Drawing.Point(890, 379)
$btnOpenOutput.Size = New-Object System.Drawing.Size(125, 30)
$btnOpenOutput.Anchor = "Top,Right"

$lblOutputExt = New-Object System.Windows.Forms.Label
$lblOutputExt.Text = "Salida final: .mp4"
$lblOutputExt.Location = New-Object System.Drawing.Point(18, 419)
$lblOutputExt.Size = New-Object System.Drawing.Size(320, 24)
$lblOutputExt.Font = New-Object System.Drawing.Font("Segoe UI Semibold", 10)

$btnDownload = New-Object System.Windows.Forms.Button
$btnDownload.Text = "DESCARGAR"
$btnDownload.Location = New-Object System.Drawing.Point(350, 415)
$btnDownload.Size = New-Object System.Drawing.Size(170, 34)

$btnCancel = New-Object System.Windows.Forms.Button
$btnCancel.Text = "Cancelar"
$btnCancel.Location = New-Object System.Drawing.Point(530, 415)
$btnCancel.Size = New-Object System.Drawing.Size(100, 34)
$btnCancel.Enabled = $false

$progress = New-Object System.Windows.Forms.ProgressBar
$progress.Location = New-Object System.Drawing.Point(18, 459)
$progress.Size = New-Object System.Drawing.Size(997, 20)
$progress.Anchor = "Top,Left,Right"
$progress.Minimum = 0
$progress.Maximum = 100

$lblStatus = New-Object System.Windows.Forms.Label
$lblStatus.Text = "Listo."
$lblStatus.Location = New-Object System.Drawing.Point(18, 486)
$lblStatus.Size = New-Object System.Drawing.Size(997, 22)
$lblStatus.Anchor = "Top,Left,Right"

$txtLog = New-Object System.Windows.Forms.TextBox
$txtLog.Multiline = $true
$txtLog.ReadOnly = $true
$txtLog.ScrollBars = "Both"
$txtLog.WordWrap = $false
$txtLog.Location = New-Object System.Drawing.Point(18, 515)
$txtLog.Size = New-Object System.Drawing.Size(997, 220)
$txtLog.Anchor = "Top,Bottom,Left,Right"
$txtLog.Font = New-Object System.Drawing.Font("Consolas", 9)

$form.Controls.AddRange(@(
    $lblUrl, $txtUrl, $btnAnalyze, $btnTools, $lblTitle, $lblTools,
    $groupMode, $groupCookies,
    $lblVideoFormat, $cmbVideoFormat, $lblVideoContainer, $cmbVideoContainer,
    $lblAudioFormat, $cmbAudioFormat, $lblAudioOutput, $cmbAudioOutput, $lblAudioQualityHint,
    $lblOutput, $txtOutput, $btnOutput, $btnOpenOutput, $lblOutputExt,
    $btnDownload, $btnCancel, $progress, $lblStatus, $txtLog
))

$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 500
$timer.Add_Tick({
    $pending = $false
    foreach ($r in $script:Readers) {
        for ($i = 0; $i -lt 200 -and $r.Pending -and $r.Pending.IsCompleted; $i++) {
            $line = $r.Pending.Result
            if ($null -eq $line) { $r.Pending = $null; break }
            if ($txtLog.TextLength -gt 64000) { $txtLog.Clear() }
            $txtLog.AppendText($line + [Environment]::NewLine)
            if ($line -match '\[download\]\s+(\d+)(?:\.\d+)?%') {
                $progress.Value = [Math]::Min(100, [int]$Matches[1])
            }
            $r.Pending = $r.Stream.ReadLineAsync()
        }
        if ($r.Pending) { $pending = $true }
    }
    if (!$pending -and $DownloadProcess.HasExited) {
        $timer.Stop()
        $code = $DownloadProcess.ExitCode
        $DownloadProcess.Dispose()
        $script:DownloadProcess = $null
        Update-ModeUI
        $btnOutput.Enabled = $true
        $groupMode.Enabled = $true
        $txtUrl.Enabled = $true
        $groupCookies.Enabled = $true
        $btnDownload.Enabled = $true
        $btnCancel.Enabled = $false
        $btnAnalyze.Enabled = $true

        if ($code -eq 0) {
            $progress.Value = 100
            $lblStatus.Text = "Completado."
        } else {
            $lblStatus.Text = "Terminó con error (código $code). Revisá el registro."
        }
        Save-Settings
    }
})

function Reset-Formats {
    $cmbVideoFormat.Items.Clear()
    $cmbAudioFormat.Items.Clear()
    $lblTitle.Text = "Sin analizar."
    $btnDownload.Enabled = $false
}
$txtUrl.Add_TextChanged({ Reset-Formats })
$cmbCookies.Add_SelectedIndexChanged({ Reset-Formats })
$txtCookieFile.Add_TextChanged({ Reset-Formats })
$btnAnalyze.Add_Click({
    Reset-Formats
    if (-not (Test-Path -LiteralPath $script:YtDlp)) {
        Show-Error "Falta tools\yt-dlp.exe. Usá el botón Actualizar."
        return
    }

    $url = $txtUrl.Text.Trim()
    if ($url -notmatch '^https?://[^\s"]+$') {
        Show-Error "Pegá una URL HTTP o HTTPS válida."
        return
    }

    try {
        $argList = Get-CommonArgs $true
    } catch {
        Show-Error $_.Exception.Message
        return
    }

    $argList.Add("--dump-single-json")
    $argList.Add("--skip-download")
    $argList.Add("--")
    $argList.Add($url)

    $btnAnalyze.Enabled = $false
    $lblStatus.Text = "Analizando enlace..."
    $form.UseWaitCursor = $true
    $form.Refresh()

    try {
        $result = Run-Capture $script:YtDlp $argList
        if ($result.ExitCode -ne 0 -or -not $result.Stdout.Trim()) {
            $message = $result.Stderr.Trim()
            if (-not $message) { $message = "yt-dlp no devolvió información." }
            throw $message
        }

        $info = $result.Stdout | ConvertFrom-Json
        if ($info._type -eq 'playlist') { throw 'Pegá el enlace de un solo video.' }
        Populate-Formats $info
        $btnDownload.Enabled = ($cmbVideoFormat.Items.Count + $cmbAudioFormat.Items.Count) -gt 0

        $title = [string]$info.title
        $durationText = ""
        if ($null -ne $info.duration -and [double]$info.duration -gt 0) {
            $ts = [TimeSpan]::FromSeconds([double]$info.duration)
            if ($ts.TotalHours -ge 1) { $durationText = " | " + $ts.ToString("h\:mm\:ss") }
            else { $durationText = " | " + $ts.ToString("m\:ss") }
        }
        $lblTitle.Text = "$title$durationText"
        $lblStatus.Text = "Análisis listo: $($cmbVideoFormat.Items.Count) formatos de video, $($cmbAudioFormat.Items.Count) formatos solo-audio."
    } catch {
        Show-Error ("No se pudo analizar el enlace.`r`n`r`n" + $_.Exception.Message)
        $lblStatus.Text = "Error de análisis."
    } finally {
        $form.UseWaitCursor = $false
        $btnAnalyze.Enabled = $true
    }
})

$btnDownload.Add_Click({
    try { Start-Download } catch { Show-Error $_.Exception.Message }
})

$btnCancel.Add_Click({
    if ($script:DownloadProcess -and -not $script:DownloadProcess.HasExited) {
        try {
            Start-Process -FilePath "$env:SystemRoot\System32\taskkill.exe" -ArgumentList @("/PID", $script:DownloadProcess.Id, "/T", "/F") -WindowStyle Hidden -Wait
        } catch {}
    }
    if ($DownloadProcess -and !$DownloadProcess.HasExited) { return }
    $timer.Stop()
    if ($DownloadProcess) { $DownloadProcess.Dispose() }
    $script:DownloadProcess = $null
    Update-ModeUI
    $btnOutput.Enabled = $true
    $groupMode.Enabled = $true
    $txtUrl.Enabled = $true
    $groupCookies.Enabled = $true
    $btnDownload.Enabled = $true
    $btnCancel.Enabled = $false
    $btnAnalyze.Enabled = $true
    $lblStatus.Text = "Cancelado."
})

$btnTools.Add_Click({
    if ($script:DownloadProcess -and -not $script:DownloadProcess.HasExited) {
        Show-Error "No se pueden actualizar las herramientas durante una descarga."
        return
    }
    $form.Enabled = $false
    try { [void](Install-Tools $true) } finally { $form.Enabled = $true }
    Update-ToolsStatus
})

$btnOutput.Add_Click({
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.Description = "Elegí la carpeta de descargas"
    $dlg.SelectedPath = $txtOutput.Text
    if ($dlg.ShowDialog($form) -eq [System.Windows.Forms.DialogResult]::OK) {
        $txtOutput.Text = $dlg.SelectedPath
        Save-Settings
    }
})

$btnOpenOutput.Add_Click({
    $path = $txtOutput.Text.Trim()
    if (-not $path) { return }
    try {
        $null = [IO.Directory]::CreateDirectory($path)
        Invoke-Item -LiteralPath $path
    } catch { Show-Error $_.Exception.Message }
})

$cmbCookies.Add_SelectedIndexChanged({
    $fileMode = ([string]$cmbCookies.SelectedItem -eq "cookies.txt")
    $txtCookieFile.Enabled = $fileMode
    $btnCookieBrowse.Enabled = $fileMode
})

$btnCookieBrowse.Add_Click({
    $dlg = New-Object System.Windows.Forms.OpenFileDialog
    $dlg.Title = "Seleccionar cookies.txt"
    $dlg.Filter = "Cookies Netscape (*.txt)|*.txt|Todos los archivos (*.*)|*.*"
    if ($dlg.ShowDialog($form) -eq [System.Windows.Forms.DialogResult]::OK) {
        $txtCookieFile.Text = $dlg.FileName
        Save-Settings
    }
})

$btnCookieHelp.Add_Click({ Show-CookieHelp })
$rbVideo.Add_CheckedChanged({ Update-ModeUI })
$rbAudio.Add_CheckedChanged({ Update-ModeUI })
$cmbVideoContainer.Add_SelectedIndexChanged({ Update-OutputLabel })
$cmbAudioOutput.Add_SelectedIndexChanged({ Update-OutputLabel })
$cmbAudioFormat.Add_SelectedIndexChanged({ Update-OutputLabel })

$form.Add_Activated({ Update-ToolsStatus })
$form.Add_FormClosing({
    param($sender, $e)
    if ($script:DownloadProcess -and -not $script:DownloadProcess.HasExited) {
        $answer = [System.Windows.Forms.MessageBox]::Show(
            "Hay una descarga en curso. ¿Querés cerrarla y cancelar el proceso?",
            "YT-DLP Portable",
            [System.Windows.Forms.MessageBoxButtons]::YesNo,
            [System.Windows.Forms.MessageBoxIcon]::Warning
        )
        if ($answer -ne [System.Windows.Forms.DialogResult]::Yes) {
            $e.Cancel = $true
            return
        }
        try {
            Start-Process -FilePath "$env:SystemRoot\System32\taskkill.exe" -ArgumentList @("/PID", $script:DownloadProcess.Id, "/T", "/F") -WindowStyle Hidden -Wait
        } catch {}
    }
    Save-Settings
})

Reset-Formats
if ($SelfTest) {
    return
}
Load-Settings
Update-ModeUI
Update-ToolsStatus
[void](Install-Tools $false)
Update-ToolsStatus

[void]$form.ShowDialog()
