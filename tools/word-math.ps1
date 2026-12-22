param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
$doc = $null
function Assert-Math($Document, $Denominator) {
    $equations = $Document.OMaths
    if ($equations.Count -ne 5) {throw "Expected 5 equations, got $($equations.Count)"}
    $fraction = $equations.Item(2).Functions.Item(1).Frac
    if ($fraction.Den.Range.Text -ne $Denominator) { throw "Unexpected denominator $($fraction.Den.Range.Text)" }
    if ($fraction.Num.Functions.Count -ne 1) { throw 'Lost exponent' }
    if ($equations.Item(3).Functions.Item(1).Rad.Deg.Range.Text -ne '3') { throw 'Incorrect root degree' }
    Write-Output "5 equations, denominator $Denominator, nested exponent and cube root OK"
}
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $doc = $word.Documents.Open([string](Join-Path $Directory 'math.docx'), $false, $true, $false)
    Assert-Math $doc '3'
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'math.pdf'),17)
    $doc.OMaths.Item(2).Functions.Item(1).Frac.Den.Range.Text = '7'
    $path = Join-Path $Directory 'edited.docx'
    $doc.SaveAs2([string]$path,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$path, $false, $true, $false)
    Assert-Math $doc '7'
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'edited.pdf'),17)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string](Join-Path $Directory 'corpus.docx'), $false, $true, $false)
    if ($doc.OMaths.Count -ne 300) { throw "Expected 300 equations, got $($doc.OMaths.Count)" }
    Write-Output '300 native Word equations OK'
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string](Join-Path $Directory 'operators.docx'), $false, $true, $false)
    if ($doc.OMaths.Count -ne 5) { throw 'Expected five operator equations' }
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'operators.pdf'),17)
    $matrix = $doc.OMaths.Item(1).Functions.Item(1).Delim.E.Item(1).Functions.Item(1).Mat
    if ($matrix.Cell(2,2).Range.Text -ne '4') { throw 'Expected 4 in second row and column' }
    $matrix.Cell(2,2).Range.Text = '9'
    $sum = $doc.OMaths.Item(3).Functions.Item(1).Nary
    if ($sum.Sup.Range.Text.Normalize([Text.NormalizationForm]::FormKC) -ne 'n') { throw "Expected sum upper bound n, got $($sum.Sup.Range.Text)" }
    $sum.Sup.Range.Text = 'k'
    $path = Join-Path $Directory 'operators-edited.docx'
    $doc.SaveAs2([string]$path,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$path, $false, $true, $false)
    $matrix = $doc.OMaths.Item(1).Functions.Item(1).Delim.E.Item(1).Functions.Item(1).Mat
    if ($matrix.Cell(2,2).Range.Text -ne '9' -or $doc.OMaths.Item(3).Functions.Item(1).Nary.Sup.Range.Text.Normalize([Text.NormalizationForm]::FormKC) -ne 'k') {throw 'Operator edits lost'}
    Write-Output 'Word matrix cell and summation edits OK'
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
