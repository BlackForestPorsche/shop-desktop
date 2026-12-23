$ErrorActionPreference = 'Stop'
$pdf = $env:LABELS_PS_PDF
$printer = $env:LABELS_PS_PRINTER
Start-Process -FilePath $pdf -Verb PrintTo -ArgumentList ('"' + $printer + '"') -WindowStyle Hidden -Wait
Write-Output $printer
