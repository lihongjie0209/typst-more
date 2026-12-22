# Operate only on the temporary copy made by verify-edit.sh.
param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$source = Join-Path $Directory 'reflow.docx'
$edited = Join-Path $Directory 'edited.docx'
$word = New-Object -ComObject Word.Application
$doc = $null
function Get-TargetLine($Document) {
    $Document.Repaginate()
    if ($Document.Paragraphs.Count -ne 2) { throw "Expected two paragraphs" }
    $range = $Document.Paragraphs.Item(1).Range
    if ($range.Text.Contains([char]11)) { throw "Hard line break in paragraph" }
    if (-not $range.Find.Execute('ReflowTarget')) { throw "Missing marker" }
    return $range.Information(10)
}
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $doc = $word.Documents.Open([string]$source, $false, $true, $false)
    $before = Get-TargetLine $doc
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'before.pdf'), 17)
    $doc.Range(0,0).InsertBefore('This sentence was added in Microsoft Word. It should make the first paragraph longer and push the last words down. ')
    $doc.SaveAs2([string]$edited,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$edited, $false, $true, $false)
    $after = Get-TargetLine $doc
    if ($after -le $before) { throw "Text did not reflow ($before -> $after)" }
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'after.pdf'), 17)
    Write-Output "Word edit: 2 paragraphs, target line $before -> $after"
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
