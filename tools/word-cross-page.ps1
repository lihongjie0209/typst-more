# Verify pagination after two separate save/reopen cycles in a temporary directory.
param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
$doc = $null
function Test-Flow($Document, $ExpectedPage, $Name) {
    $Document.Repaginate()
    if ($Document.Paragraphs.Count -ne 1 -or $Document.Sections.Count -ne 1) {
        throw 'Unexpected paragraph or section break'
    }
    $range = $Document.Content
    if ($range.Text.Contains([char]11) -or $range.Text.Contains([char]12)) {
        throw 'Unexpected manual line or page break'
    }
    if (-not $range.Find.Execute('MovingTarget')) { throw 'Missing marker' }
    $page = $range.Information(3)
    $pages = $Document.ComputeStatistics(2)
    Write-Output "$Name marker on page $page of $pages"
    if ($page -ne $ExpectedPage -or $pages -lt 2) { throw 'Unexpected pagination' }
    $Document.ExportAsFixedFormat([string](Join-Path $Directory "$Name.pdf"), 17)
}
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $doc = $word.Documents.Open([string](Join-Path $Directory 'cross-page.docx'), $false, $true, $false)
    Test-Flow $doc 1 'cross-page'
    $original = $doc.Content.Text
    $insert = 'The new material should push the marker into the next page without splitting this paragraph. ' * 3
    $doc.Range(0,0).InsertBefore($insert)
    $added = Join-Path $Directory 'expanded.docx'
    $doc.SaveAs2([string]$added,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$added, $false, $true, $false)
    Test-Flow $doc 2 'expanded'
    if ($doc.Content.Text -cne ($insert + $original)) { throw 'Inserted text changed' }
    [void]$doc.Range(0,$insert.Length).Delete()
    $restored = Join-Path $Directory 'restored.docx'
    $doc.SaveAs2([string]$restored,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$restored, $false, $true, $false)
    Test-Flow $doc 1 'restored'
    if ($doc.Content.Text -cne $original) { throw 'Original text not restored' }
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
