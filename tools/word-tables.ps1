param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
$doc = $null
function Assert-Table($Document, $Kind, $Value) {
    $outer = $Document.Tables.Item(1)
    if ($outer.Rows.Item(1).HeadingFormat -eq 0) { throw "Missing native header in $Kind" }
    if ($Kind -eq 'header') {
        if ($Document.Tables.Count -ne 1 -or $outer.Rows.Count -ne 41) { throw 'Split table or missing rows' }
        if ($Document.ComputeStatistics(2) -lt 2) { throw 'Expected multiple pages' }
        $cell = $outer.Cell(41,2)
    } else {
        $inner = $outer.Cell(2,1).Tables.Item(1)
        if ($inner.NestingLevel -ne 2) { throw 'Lost nested table' }
        $cell = $inner.Cell(2,2)
    }
    if ($cell.Range.Text.TrimEnd([char]7, [char]13) -ne $Value) { throw "Unexpected $Kind cell value $($cell.Range.Text)" }
    return $cell
}
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    foreach ($kind in 'header','nested') {
        $path = Join-Path $Directory "$kind.docx"
        $doc = $word.Documents.Open([string]$path, $false, $true, $false)
        $old = if ($kind -eq 'header') {'39'} else {'12'}
        $cell = Assert-Table $doc $kind $old
        $doc.ExportAsFixedFormat([string](Join-Path $Directory "$kind.pdf"),17)
        $cell.Range.Text = '75'
        $saved = Join-Path $Directory "$kind-edited.docx"
        $doc.SaveAs2([string]$saved,16)
        $doc.Close([ref]0)
        $doc = $null
        $doc = $word.Documents.Open([string]$saved,$false,$true,$false)
        $null = Assert-Table $doc $kind '75'
        Write-Output "$kind native Word table, header and cell edit OK"
        $doc.Close([ref]0)
        $doc = $null
    }
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
