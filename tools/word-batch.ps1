# Run on a dedicated staging directory containing trusted DOCX copies.
param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$word = New-Object -ComObject Word.Application
try {
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3
    $build = "$($word.Version)-$($word.Build)"
    Set-Content -LiteralPath (Join-Path $Directory 'version.txt') -Value $build -Encoding ASCII
    foreach ($file in @(Get-ChildItem -LiteralPath $Directory -Filter "*.docx" -File)) {
        Write-Output ("Opening " + $file.Name)
        $doc = $null
        try {
            $target = [string][IO.Path]::ChangeExtension($file.FullName, ".pdf")
            if (Test-Path -LiteralPath $target) {continue}
            $doc = $word.Documents.Open([string]$file.FullName, $false, $true, $false)
            Write-Output ("Exporting " + $target)
            $doc.ExportAsFixedFormat([string]$target, 17)
            Write-Output $file.BaseName
        } catch {
            Write-Warning "$($file.Name) $($_.Exception.Message)"
        } finally {
            if ($null -ne $doc) { $doc.Close([ref]0) }
        }
    }
} finally { $word.Quit([ref]0) }
