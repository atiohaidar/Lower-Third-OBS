$ErrorActionPreference = "Stop"

$srcDll = Join-Path $PSScriptRoot "target\release\obs_lower_third.dll"
if (-not (Test-Path $srcDll)) {
    Write-Host "Building release DLL first..."
    Push-Location $PSScriptRoot
    cargo build --release
    Pop-Location
}

$obsProc = Get-Process obs64 -ErrorAction SilentlyContinue
if ($obsProc) {
    Write-Warning "OBS Studio is currently running (PID $($obsProc.Id)). Please close OBS Studio first, then re-run install.ps1."
    exit 1
}

$pluginDir = "C:\ProgramData\obs-studio\plugins\obs-lower-third\bin\64bit"
New-Item -ItemType Directory -Force -Path $pluginDir | Out-Null
Copy-Item -Force $srcDll (Join-Path $pluginDir "obs-lower-third.dll")
Write-Host "Installed Native OBS Plugin DLL to: $(Join-Path $pluginDir 'obs-lower-third.dll')"

# Clean up legacy Browser Dock entry from user.ini if present (v0.8.0 uses pure Native Qt6 Dock!)
$userIni = Join-Path $env:APPDATA "obs-studio\user.ini"
$oldUrl = "http://127.0.0.1:17420/dock"
if (Test-Path $userIni) {
    $lines = Get-Content -Path $userIni -Encoding UTF8
    $updated = $false
    $newLines = New-Object System.Collections.Generic.List[string]
    foreach ($line in $lines) {
        if ($line -match '^ExtraBrowserDocks=(.*)$' -and $line -like "*$oldUrl*") {
            try {
                $arr = @($Matches[1].Trim() | ConvertFrom-Json) | Where-Object { $_.url -ne $oldUrl }
                $newJson = if ($arr.Count -eq 0) { "[]" } else { ConvertTo-Json -InputObject @($arr) -Compress }
                $newLines.Add("ExtraBrowserDocks=$newJson")
                $updated = $true
                Write-Host "Removed legacy Browser Dock entry from user.ini (replaced by Native Qt6 Dock)."
                continue
            } catch {}
        }
        $newLines.Add($line)
    }
    if ($updated) {
        [System.IO.File]::WriteAllLines($userIni, $newLines, (New-Object System.Text.UTF8Encoding($false)))
    }
}

Write-Host "Done! Open OBS Studio -> Menu 'Docks' -> check 'Lower Third Control' (100% Native Qt6 Dock!)."
