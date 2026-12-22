param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
$doc = $null
function Check-Links($Document) {
    $urls = @($Document.Hyperlinks | ForEach-Object { $_.Address })
    $targets = @($Document.Hyperlinks | ForEach-Object { $_.SubAddress } | Where-Object { $_ })
    if ($urls -notcontains 'https://example.org/?a=1&b=2') { throw "External link lost ($urls)" }
    if ($targets.Count -ne 1 -or -not $Document.Bookmarks.Exists($targets[0])) { throw "Invalid internal link ($targets)" }
    $bookmark = $Document.Bookmarks.Item($targets[0]).Range
    if ($bookmark.Text -notmatch 'Introduction') { throw 'Wrong bookmark' }
    $jump = $Document.Hyperlinks | Where-Object { $_.SubAddress -eq $targets[0] }
    if ($jump.Address) { throw 'Expected an internal bookmark' }
    $jump.Range.Select()
    [void]$jump.Follow()
    if ($Document.Application.Selection.Start -ne $bookmark.Start) { throw 'Internal jump failed' }

}
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $doc = $word.Documents.Open([string](Join-Path $Directory 'native.docx'), $false, $true, $false)
    $doc.Repaginate()
    if ($doc.ComputeStatistics(2) -ne 2) { throw 'Expected two pages' }
    if ($doc.Footnotes.Count -ne 2) { throw 'Expected two footnotes' }
    Check-Links $doc
    if ($doc.Sections.Item(1).Footers.Item(1).Range.Fields.Count -ne 2) {throw 'Expected two footer fields'}
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'native.pdf'), 17)
    $header = $doc.Sections.Item(1).Headers.Item(1).Range
    if (-not $header.Find.Execute('Example report')) {throw 'Missing header'}
    $header.Text = 'Edited report'
    $footer = $doc.Sections.Item(1).Footers.Item(1).Range
    if (-not $footer.Find.Execute('Page')) {throw 'Missing footer'}
    $footer.Text = 'Sheet'
    $doc.Footnotes.Item(1).Delete()
    $end = $doc.Content.End - 1
    [void]$doc.Footnotes.Add($doc.Range($end,$end),[Type]::Missing,'Added note.')
    $end = $doc.Content.End - 1
    $doc.Range($end,$end).InsertBreak(7)
    $doc.Repaginate()
    foreach ($section in $doc.Sections) { [void]$section.Footers.Item(1).Range.Fields.Update() }
    $path = Join-Path $Directory 'changed.docx'
    $doc.SaveAs2([string]$path,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$path, $false, $true, $false)
    Check-Links $doc
    if ($doc.Footnotes.Count -ne 2 -or $doc.Footnotes.Item(1).Range.Text -notmatch 'Second note' -or $doc.Footnotes.Item(2).Range.Text -notmatch 'Added note') { throw 'Unexpected footnote order' }
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'changed.pdf'), 17)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string](Join-Path $Directory 'variants.docx'), $false, $true, $false)
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'variants.pdf'), 17)
    Write-Output 'Native Word edit, hyperlinks and footnotes OK'
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
