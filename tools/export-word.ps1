param([Parameter(Mandatory=$true)][string]$InputFile,[Parameter(Mandatory=$true)][string]$Pdf)
$ErrorActionPreference = "Stop"
if (Test-Path -LiteralPath $Pdf) {throw "Output exists"}
$word = New-Object -ComObject Word.Application
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $doc = $word.Documents.Open($InputFile, $false, $true, $false)
    try { $doc.ExportAsFixedFormat($Pdf, 17) }
    finally { $doc.Close([ref]0) }
} finally { $word.Quit([ref]0) }
