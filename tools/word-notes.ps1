# Exercise only locally generated copies. No hyperlink is followed.
param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
$doc = $null
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    foreach ($case in @(
        @('early-note', 2, 1, 'Note body', 2),
        @('continued-note', 3, 2, 'NoteEnd', 3),
        @('c-aatmay', 19, 14, 'section regarding Francis', 11)
    )) {
        $name, $count, $index, $label, $pages = $case
        $file = Join-Path $Directory "$name.docx"
        if (-not (Test-Path -LiteralPath $file)) {continue}
        $doc = $word.Documents.Open([string]$file, $false, $true, $false)
        $doc.Repaginate()
        $actual = $doc.ComputeStatistics(2)
        if ($actual -ne $pages) {throw "$name expected $pages pages, got $actual"}
        $doc.ExportAsFixedFormat([string](Join-Path $Directory "$name.pdf"),17)
        $before = $doc.Content.Text
        if ($doc.Footnotes.Count -ne $count) {throw "$name wrong footnote count"}
        $note = $doc.Footnotes.Item([int]$index)
        if ($note.Range.Text -notmatch $label -or $before -match $label) {throw "$name misplaced text"}
        $links = $note.Range.Hyperlinks.Count
        if ($name -ne 'early-note' -and $links -lt 1) {throw "$name missing link"}
        $note.Range.InsertAfter(' NoteEditVerified')
        $path = Join-Path $Directory "$name-edited.docx"
        $doc.SaveAs2([string]$path,16)
        $doc.Close([ref]0)
        $doc = $null
        $doc = $word.Documents.Open([string]$path, $false, $true, $false)
        $edited = $doc.Footnotes.Item([int]$index)
        if ($edited.Range.Text -notmatch 'NoteEditVerified' -or $edited.Range.Text -notmatch $label -or
            $edited.Range.Hyperlinks.Count -ne $links -or $doc.Content.Text -cne $before -or
            $doc.Footnotes.Count -ne $count) {throw "$name failed after save"}
        Write-Output "$name $pages pages, $count notes, edited note $index, $links links intact"
        $doc.Close([ref]0)
        $doc = $null
    }
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
