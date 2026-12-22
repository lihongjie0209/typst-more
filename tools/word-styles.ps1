# Exercise built-in Word style IDs independently of the UI language.
param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
$source = Join-Path $Directory 'styles.docx'
$edited = Join-Path $Directory 'restyled.docx'
$doc = $null
function Get-TextRange($Document, $Text) {
    $range = $Document.Content
    if (-not $range.Find.Execute($Text)) { throw "Cannot find $Text" }
    return $range
}
function Assert-Style($Document, $Text, $Id, $Size, $Color) {
    $range = Get-TextRange $Document $Text
    $style = $Document.Styles.Item([int]$Id)
    if ($range.Paragraphs.Item(1).Style.NameLocal -ne $style.NameLocal) {
        throw "Incorrect style on $Text"
    }
    if ($range.Font.Size -ne $Size -or $range.Font.Color -ne $Color) {
        throw "Incorrect format on $Text, got $($range.Font.Size) pt, color $($range.Font.Color)"
    }
}
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $doc = $word.Documents.Open([string]$source, $false, $true, $false)
    Assert-Style $doc 'First chapter' -2 18 0x684513
    Assert-Style $doc 'Final paragraph' -1 12 0
    $accent = (Get-TextRange $doc 'accent').Font.Color
    $details = (Get-TextRange $doc 'Details').Font.Size
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'original-styles.pdf'), 17)
    $doc.Styles.Item(-2).Font.Color = 0x3441AB
    $doc.Styles.Item(-2).Font.Size = 16
    $doc.Styles.Item(-1).Font.Color = 0x655A12
    $doc.Styles.Item(-1).Font.Size = 11
    $doc.SaveAs2([string]$edited,16)
    $doc.Close([ref]0)
    $doc = $null
    $doc = $word.Documents.Open([string]$edited, $false, $true, $false)
    foreach ($text in @('First chapter','Second chapter')) {
        Assert-Style $doc $text -2 16 0x3441AB
    }
    foreach ($text in @('Body with','Another paragraph','Final paragraph')) {
        Assert-Style $doc $text -1 11 0x655A12
    }
    Assert-Style $doc 'Details' -3 $details 0
    Assert-Style $doc 'accent' -1 11 $accent
    if ((Get-TextRange $doc 'bold').Font.Bold -ne -1) { throw 'Bold lost' }
    $doc.ExportAsFixedFormat([string](Join-Path $Directory 'restyled.pdf'), 17)
    Write-Output 'Word styles OK (2 headings, 3 body paragraphs, subheading, accent and bold)'
} finally {
    if ($null -ne $doc) { $doc.Close([ref]0) }
    $word.Quit([ref]0)
}
