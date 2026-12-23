$ErrorActionPreference = 'Stop'
$pdf = $env:LABELS_PS_PDF
$printerName = $env:LABELS_PS_PRINTER
$sku = $env:LABELS_PS_SKU
$dpi = [int]$env:LABELS_PS_DPI
$script:rotate = $env:LABELS_PS_ROTATE
$widthPt = 0.0; [void][double]::TryParse($env:LABELS_PS_WIDTH_PT, [ref]$widthPt)
$heightPt = 0.0; [void][double]::TryParse($env:LABELS_PS_HEIGHT_PT, [ref]$heightPt)

try {
  Add-Type -AssemblyName System.Drawing
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  [void][Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
  [void][Windows.Data.Pdf.PdfDocument, Windows.Data.Pdf, ContentType = WindowsRuntime]
  [void][Windows.Data.Pdf.PdfPageRenderOptions, Windows.Data.Pdf, ContentType = WindowsRuntime]
  [void][Windows.Storage.Streams.InMemoryRandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]
} catch {
  [Console]::Error.WriteLine("Windows PDF renderer unavailable: " + $_.Exception.Message)
  exit 3
}

$extensions = [System.WindowsRuntimeSystemExtensions].GetMethods()
$asTaskOp = $extensions | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
} | Select-Object -First 1
$asTaskAction = $extensions | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction'
} | Select-Object -First 1

function Wait-Op($op, [Type]$type) {
  $task = $asTaskOp.MakeGenericMethod($type).Invoke($null, @($op))
  [void]$task.Wait(-1)
  return $task.Result
}
function Wait-Action($action) {
  $task = $asTaskAction.Invoke($null, @($action))
  [void]$task.Wait(-1)
}

try {
  $full = (Resolve-Path -LiteralPath $pdf).Path
  $file = Wait-Op ([Windows.Storage.StorageFile]::GetFileFromPathAsync($full)) ([Windows.Storage.StorageFile])
  $doc = Wait-Op ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
  $script:bitmaps = New-Object System.Collections.ArrayList
  for ($i = 0; $i -lt $doc.PageCount; $i++) {
    $page = $doc.GetPage($i)
    $opts = New-Object Windows.Data.Pdf.PdfPageRenderOptions
    $opts.DestinationWidth = [uint32][Math]::Max(1, [Math]::Round($page.Size.Width / 96.0 * $dpi))
    $opts.DestinationHeight = [uint32][Math]::Max(1, [Math]::Round($page.Size.Height / 96.0 * $dpi))
    $ras = New-Object Windows.Storage.Streams.InMemoryRandomAccessStream
    Wait-Action ($page.RenderToStreamAsync($ras, $opts))
    $reader = [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($ras.GetInputStreamAt(0))
    $mem = New-Object System.IO.MemoryStream
    $reader.CopyTo($mem)
    $mem.Position = 0
    $decoded = [System.Drawing.Bitmap]::FromStream($mem)
    [void]$script:bitmaps.Add((New-Object System.Drawing.Bitmap($decoded)))
    $decoded.Dispose(); $mem.Dispose(); $reader.Dispose(); $ras.Dispose(); $page.Dispose()
  }
} catch {
  [Console]::Error.WriteLine("Windows PDF renderer failed: " + $_.Exception.Message)
  exit 3
}
if ($script:bitmaps.Count -eq 0) { throw "The label PDF had no pages." }

$pd = New-Object System.Drawing.Printing.PrintDocument
$pd.PrinterSettings.PrinterName = $printerName
if (-not $pd.PrinterSettings.IsValid) { throw "Printer not found: $printerName" }
$pd.DocumentName = 'Black Forest label'
$pd.PrintController = New-Object System.Drawing.Printing.StandardPrintController
$pd.DefaultPageSettings.Margins = New-Object System.Drawing.Printing.Margins(0, 0, 0, 0)

$paper = $null
if ($sku) {
  foreach ($candidate in $pd.PrinterSettings.PaperSizes) {
    if ($candidate.PaperName -like "*$sku*") { $paper = $candidate; break }
  }
}
if (-not $paper -and $widthPt -gt 0 -and $heightPt -gt 0) {
  $wanted = @([int][Math]::Round($widthPt / 72.0 * 100), [int][Math]::Round($heightPt / 72.0 * 100))
  foreach ($candidate in $pd.PrinterSettings.PaperSizes) {
    $pair = @($candidate.Width, $candidate.Height)
    $direct = ([Math]::Abs($pair[0] - $wanted[0]) -le 6) -and ([Math]::Abs($pair[1] - $wanted[1]) -le 6)
    $turned = ([Math]::Abs($pair[0] - $wanted[1]) -le 6) -and ([Math]::Abs($pair[1] - $wanted[0]) -le 6)
    if ($direct -or $turned) { $paper = $candidate; break }
  }
  if (-not $paper) {
    $paper = New-Object System.Drawing.Printing.PaperSize('Black Forest label', $wanted[0], $wanted[1])
  }
}
if ($paper) { $pd.DefaultPageSettings.PaperSize = $paper }

$script:pageIndex = 0
$pd.add_PrintPage({
  param($sender, $e)
  $source = $script:bitmaps[$script:pageIndex]
  $work = $source
  $pageWide = $e.PageBounds.Width -gt $e.PageBounds.Height
  $imageWide = $source.Width -gt $source.Height
  if ($script:rotate -ne 'none' -and $pageWide -ne $imageWide) {
    $work = New-Object System.Drawing.Bitmap($source)
    if ($script:rotate -eq 'ccw') {
      $work.RotateFlip([System.Drawing.RotateFlipType]::Rotate270FlipNone)
    } else {
      $work.RotateFlip([System.Drawing.RotateFlipType]::Rotate90FlipNone)
    }
  }
  $bw = [double]$e.PageBounds.Width
  $bh = [double]$e.PageBounds.Height
  $scale = [Math]::Min($bw / $work.Width, $bh / $work.Height)
  $dw = $work.Width * $scale
  $dh = $work.Height * $scale
  $dx = -[double]$e.PageSettings.HardMarginX + ($bw - $dw) / 2
  $dy = -[double]$e.PageSettings.HardMarginY + ($bh - $dh) / 2
  $g = $e.Graphics
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.DrawImage($work, (New-Object System.Drawing.RectangleF($dx, $dy, $dw, $dh)))
  if (-not [object]::ReferenceEquals($work, $source)) { $work.Dispose() }
  $script:pageIndex++
  $e.HasMorePages = ($script:pageIndex -lt $script:bitmaps.Count)
})
$pd.Print()
foreach ($bmp in $script:bitmaps) { $bmp.Dispose() }
Write-Output $printerName
