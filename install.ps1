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
Write-Host "Installed DLL to: $(Join-Path $pluginDir 'obs-lower-third.dll')"

# Auto-register "Lower Third Control" Dock in OBS user.ini (ExtraBrowserDocks)
$userIni = Join-Path $env:APPDATA "obs-studio\user.ini"
$dockUrl = "http://127.0.0.1:17420/dock"
if (Test-Path $userIni) {
    $lines = Get-Content -Path $userIni -Encoding UTF8
    $updated = $false
    $newLines = New-Object System.Collections.Generic.List[string]
    foreach ($line in $lines) {
        if ($line -match '^ExtraBrowserDocks=(.*)$') {
            $jsonRaw = $Matches[1].Trim()
            if ($jsonRaw -notlike "*$dockUrl*") {
                try {
                    $arr = @($jsonRaw | ConvertFrom-Json)
                    $arr += [PSCustomObject]@{
                        title = "Lower Third Control"
                        url   = $dockUrl
                        uuid  = "c4f9b2a17e3d49b8a1d5e2f7c8b90421"
                    }
                    $newJson = ConvertTo-Json -InputObject $arr -Compress
                    $newLines.Add("ExtraBrowserDocks=$newJson")
                    $updated = $true
                    Write-Host "Registered OBS Dock: 'Lower Third Control' ($dockUrl)"
                    continue
                } catch {
                    Write-Warning "Could not parse ExtraBrowserDocks JSON; add manually in OBS Docks -> Custom Browser Docks -> $dockUrl"
                }
            } else {
                Write-Host "OBS Dock 'Lower Third Control' is already registered."
                $updated = $true
            }
        }
        $newLines.Add($line)
    }
    if ($updated) {
        [System.IO.File]::WriteAllLines($userIni, $newLines, (New-Object System.Text.UTF8Encoding($false)))
    }
}

Write-Host "Done! Open OBS Studio -> Menu 'Docks' -> check 'Lower Third Control'."
