# SPDX-License-Identifier: Apache-2.0
<#
.SYNOPSIS
    Upgrade and downgrade lifecycle test for the TPMS Workbench MSI (P0-23).

.DESCRIPTION
    Runs as administrator inside a fresh Windows Sandbox (or on a clean VM
    checkpoint). Needs two MSIs of the same product in -ArtifactsDir: build N
    (-FromVersion) and the newer build N+1 (-ToVersion). Steps:

      1. preflight    elevated; both MSIs present and N < N+1; the machine has no
                      TPMS Workbench installation yet
      2. install N    msiexec /i <N> /qn /norestart /l*v install-N.log; verify the
                      four files, Apps and Features DisplayVersion = N, the Start
                      Menu shortcut and the .tpms association
      3. seed data    run the installed tpms-app.exe --smoke-test (must exit 0), set
                      "theme": "dark" in %APPDATA%\TPMSWorkbench\config\settings.json
                      and record the file's SHA-256
      4. upgrade      msiexec /i <N+1> /qn /norestart /l*v upgrade.log over N; verify
                      Apps and Features now shows only N+1, the files/shortcut/
                      association survived, settings.json is byte-identical to the
                      seeded copy
      5. run N+1      tpms-app.exe --smoke-test exits 0, the log has "smoke test
                      passed" and the saved theme is still "dark"
      6. downgrade    msiexec /i <N> /qn is refused: nonzero exit and the log says
                      "A newer version of TPMS Workbench is already installed";
                      N+1 stays installed and settings.json is still unchanged
      7. uninstall    msiexec /x <N+1> /qn /norestart /l*v uninstall.log; folder,
                      Apps and Features entry, shortcut and .tpms keys are gone while
                      %APPDATA%\TPMSWorkbench (with the dark theme) and
                      %LOCALAPPDATA%\TPMSWorkbench remain

    Every step prints PASS or FAIL and is recorded in
    <OutDir>\upgrade-test-report.txt together with all MSI logs, settings copies
    and the app's logs/settings. Exit code 0 only when every step passed, 1
    otherwise. The script never needs the network.

    -SelfTest exercises the helpers (version compare, MSI pair discovery, settings
    edit, downgrade verdict, report text) without changing the machine.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File installer\upgrade-test.ps1 -ArtifactsDir C:\TPMS\dist -FromVersion 0.1.0 -ToVersion 0.2.0

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File installer\upgrade-test.ps1 -SelfTest
#>
[CmdletBinding()]
param(
    [string]$ArtifactsDir = 'C:\TPMS\dist',
    [string]$OutDir = '',
    [string]$FromVersion = '',
    [string]$ToVersion = '',
    [switch]$ShutdownOnPass,
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$ProductName = 'TPMS Workbench'
$ProgIdName = 'TPMSWorkbench.Document'
$SmokeTimeoutMs = 120000
$MsiTimeoutMs = 300000
$DowngradeMessage = 'A newer version of TPMS Workbench is already installed'

$InstallDir = Join-Path $env:ProgramFiles $ProductName
$ShortcutPath = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\TPMS Workbench\TPMS Workbench.lnk'
$RoamingData = Join-Path $env:APPDATA 'TPMSWorkbench'
$LocalData = Join-Path $env:LOCALAPPDATA 'TPMSWorkbench'
$SettingsFile = Join-Path $RoamingData 'config\settings.json'
$LogDir = Join-Path $LocalData 'logs'
$TpmsKey = 'HKLM:\SOFTWARE\Classes\.tpms'
$ProgIdRegKey = 'HKLM:\SOFTWARE\Classes\' + $ProgIdName

$script:Results = New-Object System.Collections.ArrayList
$script:Failed = 0

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------

function Add-Result {
    param([string]$Step, [bool]$Ok, [string]$Detail)
    if ($Ok) { $status = 'PASS' } else { $status = 'FAIL'; $script:Failed++ }
    $line = '{0} {1}: {2}' -f $status, $Step, $Detail
    Write-Host $line
    [void]$script:Results.Add($line)
}

function Get-MsiVersion {
    param([string]$FileName)
    if ($FileName -match '^TPMS-Workbench-(?<version>[0-9]+(\.[0-9]+){0,2})-x64\.msi$') {
        return $Matches['version']
    }
    return $null
}

function Test-VersionText {
    param([string]$Version)
    if ($Version -match '^[0-9]+(\.[0-9]+){0,2}$') { return $true }
    return $false
}

function Compare-MsiVersion {
    param([string]$Left, [string]$Right)
    $leftParts = @((($Left -split '\.') + @('0', '0', '0')) | Select-Object -First 3 | ForEach-Object { [int]$_ })
    $rightParts = @((($Right -split '\.') + @('0', '0', '0')) | Select-Object -First 3 | ForEach-Object { [int]$_ })
    for ($i = 0; $i -lt 3; $i++) {
        if ($leftParts[$i] -lt $rightParts[$i]) { return -1 }
        if ($leftParts[$i] -gt $rightParts[$i]) { return 1 }
    }
    return 0
}

function Find-PairMsi {
    param(
        [string]$Directory,
        [string]$From = '',
        [string]$To = ''
    )
    if (-not (Test-Path -LiteralPath $Directory -PathType Container)) {
        throw "artifacts folder not found: $Directory"
    }
    if ($From -ne '' -or $To -ne '') {
        if ($From -eq '' -or $To -eq '') {
            throw 'pass both -FromVersion and -ToVersion, or neither'
        }
        if (-not (Test-VersionText $From)) { throw "invalid -FromVersion: $From (use 1-3 numeric fields)" }
        if (-not (Test-VersionText $To)) { throw "invalid -ToVersion: $To (use 1-3 numeric fields)" }
        if ((Compare-MsiVersion $From $To) -ge 0) {
            throw "-FromVersion $From must be older than -ToVersion $To"
        }
        $fromPath = Join-Path $Directory ('TPMS-Workbench-{0}-x64.msi' -f $From)
        $toPath = Join-Path $Directory ('TPMS-Workbench-{0}-x64.msi' -f $To)
        if (-not (Test-Path -LiteralPath $fromPath -PathType Leaf)) { throw "MSI not found: $fromPath" }
        if (-not (Test-Path -LiteralPath $toPath -PathType Leaf)) { throw "MSI not found: $toPath" }
        return @{ FromPath = $fromPath; ToPath = $toPath; FromVersion = $From; ToVersion = $To }
    }

    $found = @(Get-ChildItem -LiteralPath $Directory -Filter 'TPMS-Workbench-*-x64.msi' -File)
    $versions = @()
    foreach ($file in $found) {
        $version = Get-MsiVersion $file.Name
        if ($null -ne $version) { $versions += $version }
    }
    $unique = @($versions | Sort-Object -Unique)
    if ($unique.Count -ne 2) {
        throw ("need exactly two TPMS-Workbench-*-x64.msi versions in {0} (found {1}: {2}); pass -FromVersion and -ToVersion" -f $Directory, $unique.Count, ($unique -join ', '))
    }
    $older = $unique[0]
    $newer = $unique[1]
    if ((Compare-MsiVersion $older $newer) -gt 0) {
        $older = $unique[1]
        $newer = $unique[0]
    }
    return @{
        FromPath = (Join-Path $Directory ('TPMS-Workbench-{0}-x64.msi' -f $older))
        ToPath = (Join-Path $Directory ('TPMS-Workbench-{0}-x64.msi' -f $newer))
        FromVersion = $older
        ToVersion = $newer
    }
}

function Get-StringSha256 {
    param([string]$Path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $hash = $sha.ComputeHash([IO.File]::ReadAllBytes($Path))
    } finally {
        $sha.Dispose()
    }
    return ([BitConverter]::ToString($hash) -replace '-', '').ToLowerInvariant()
}

function Set-SettingsTheme {
    param([string]$Path, [string]$Theme)
    $text = [IO.File]::ReadAllText($Path)
    $pattern = '("theme"\s*:\s*")[^"]*(")'
    if ($text -notmatch $pattern) { throw "no theme field in $Path" }
    $updated = [regex]::Replace($text, $pattern, ('${1}' + $Theme + '${2}'))
    [IO.File]::WriteAllText($Path, $updated, (New-Object System.Text.UTF8Encoding($false)))
}

function Get-SettingsTheme {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return '' }
    $json = [IO.File]::ReadAllText($Path) | ConvertFrom-Json
    $property = $json.PSObject.Properties['theme']
    if ($null -eq $property -or $null -eq $property.Value) { return '' }
    return [string]$property.Value
}

function Test-DowngradeRejected {
    param([int]$ExitCode, [string]$LogText)
    if ($ExitCode -eq 0) { return $false }
    if ($null -eq $LogText) { return $false }
    return ($LogText -match [regex]::Escape($DowngradeMessage))
}

function New-ReportText {
    param([string[]]$Header, [string[]]$Lines, [int]$Failed)
    if ($Failed -eq 0) { $result = 'RESULT: PASS (exit 0)' } else { $result = "RESULT: FAIL ($Failed failed, exit 1)" }
    $all = @($Header) + @('') + @($Lines) + @('', $result)
    return ($all -join "`r`n") + "`r`n"
}

function Write-Report {
    param([string[]]$Header, [string]$Directory)
    $text = New-ReportText -Header $Header -Lines @($script:Results) -Failed $script:Failed
    $path = Join-Path $Directory 'upgrade-test-report.txt'
    [IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host ('report: ' + $path)
}

function Test-Administrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object -TypeName Security.Principal.WindowsPrincipal -ArgumentList $identity
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Invoke-Process {
    param(
        [string]$FilePath,
        [string[]]$ArgumentList,
        [int]$TimeoutMs,
        [string]$Label
    )
    $process = Start-Process -FilePath $FilePath -ArgumentList $ArgumentList -PassThru
    # Read the handle before waiting: without it PowerShell 5.1 can report no ExitCode
    # for a process that has already exited.
    $null = $process.Handle
    if (-not $process.WaitForExit($TimeoutMs)) {
        try { $process.Kill() } catch { }
        throw ("{0} did not finish within {1} s" -f $Label, [math]::Round($TimeoutMs / 1000))
    }
    return $process.ExitCode
}

function Get-PropertyString {
    param($Object, [string]$Name)
    if ($null -eq $Object) { return '' }
    $property = $Object.PSObject.Properties[$Name]
    if ($null -eq $property -or $null -eq $property.Value) { return '' }
    return [string]$property.Value
}

function Get-RegistryValue {
    param([string]$Path, [string]$Name = '(default)')
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    $item = Get-ItemProperty -LiteralPath $Path -ErrorAction SilentlyContinue
    if ($null -eq $item) { return $null }
    $property = $item.PSObject.Properties[$Name]
    if ($null -eq $property -or $null -eq $property.Value) { return $null }
    return [string]$property.Value
}

function Get-TpmsArpEntry {
    $parents = @(
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
    )
    $found = @()
    foreach ($parent in $parents) {
        if (-not (Test-Path -LiteralPath $parent)) { continue }
        $found += @(Get-ItemProperty -Path (Join-Path $parent '*') -ErrorAction SilentlyContinue | Where-Object {
            (Get-PropertyString -Object $_ -Name 'DisplayName') -eq $ProductName
        })
    }
    return $found
}

function Get-NewestLogFile {
    if (-not (Test-Path -LiteralPath $LogDir -PathType Container)) { return $null }
    return (Get-ChildItem -LiteralPath $LogDir -Filter 'tpms-workbench.*.log' -File | Sort-Object LastWriteTime -Descending | Select-Object -First 1)
}

function Invoke-AppSmoke {
    param([string]$ExePath, [int]$TimeoutMs)
    return (Invoke-Process -FilePath $ExePath -ArgumentList @('--smoke-test') -TimeoutMs $TimeoutMs -Label 'tpms-app.exe --smoke-test')
}

function Get-ExpectedOpenCommand {
    return ('"' + (Join-Path $InstallDir 'tpms-app.exe') + '" "%1"')
}

function Test-TpmsAssociation {
    $registeredProgId = Get-RegistryValue -Path $TpmsKey
    $contentType = Get-RegistryValue -Path $TpmsKey -Name 'Content Type'
    $openCommand = Get-RegistryValue -Path (Join-Path $ProgIdRegKey 'shell\open\command')
    return (($registeredProgId -eq $ProgIdName) -and ($contentType -eq 'application/x-tpms') -and ($openCommand -eq (Get-ExpectedOpenCommand)))
}

function Invoke-SelfTest {
    $checks = New-Object System.Collections.ArrayList
    [void]$checks.Add(@('0.1.0 is older than 0.2.0', ((Compare-MsiVersion '0.1.0' '0.2.0') -eq -1)))
    [void]$checks.Add(@('0.2.0 is newer than 0.1.0', ((Compare-MsiVersion '0.2.0' '0.1.0') -eq 1)))
    [void]$checks.Add(@('1.0 equals 1.0.0', ((Compare-MsiVersion '1.0' '1.0.0') -eq 0)))
    [void]$checks.Add(@('0.9.0 is older than 0.10.0', ((Compare-MsiVersion '0.9.0' '0.10.0') -eq -1)))
    [void]$checks.Add(@('2.0.1 is newer than 2.0.0', ((Compare-MsiVersion '2.0.1' '2.0.0') -eq 1)))
    [void]$checks.Add(@('version text accepts 1.2.3', (Test-VersionText '1.2.3')))
    [void]$checks.Add(@('version text rejects 1.2.3.4', (-not (Test-VersionText '1.2.3.4'))))
    [void]$checks.Add(@('version text rejects text', (-not (Test-VersionText 'beta'))))

    $temp = Join-Path ([IO.Path]::GetTempPath()) ('tpms-upgrade-selftest-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $temp -Force | Out-Null
    try {
        $first = Join-Path $temp 'TPMS-Workbench-0.1.0-x64.msi'
        New-Item -ItemType File -Path $first -Force | Out-Null
        $emptyThrows = $false
        try { [void](Find-PairMsi -Directory $temp) } catch { $emptyThrows = $true }
        [void]$checks.Add(@('one MSI without versions is an error', $emptyThrows))
        $missingThrows = $false
        try { [void](Find-PairMsi -Directory $temp -From '0.1.0' -To '0.2.0') } catch { $missingThrows = $true }
        [void]$checks.Add(@('explicit pair with a missing newer MSI is rejected', $missingThrows))

        $second = Join-Path $temp 'TPMS-Workbench-0.2.0-x64.msi'
        New-Item -ItemType File -Path $second -Force | Out-Null
        $auto = Find-PairMsi -Directory $temp
        [void]$checks.Add(@('auto pair picks the older as from', (($auto.FromVersion -eq '0.1.0') -and ($auto.ToVersion -eq '0.2.0') -and ($auto.FromPath -eq $first) -and ($auto.ToPath -eq $second))))
        $explicit = Find-PairMsi -Directory $temp -From '0.1.0' -To '0.2.0'
        [void]$checks.Add(@('explicit pair resolves both MSIs', (($explicit.FromPath -eq $first) -and ($explicit.ToPath -eq $second))))
        $equalThrows = $false
        try { [void](Find-PairMsi -Directory $temp -From '0.2.0' -To '0.2.0') } catch { $equalThrows = $true }
        [void]$checks.Add(@('from version must be older than to version', $equalThrows))
        $halfThrows = $false
        try { [void](Find-PairMsi -Directory $temp -From '0.1.0') } catch { $halfThrows = $true }
        [void]$checks.Add(@('only one version flag is an error', $halfThrows))

        $third = Join-Path $temp 'TPMS-Workbench-0.3.0-x64.msi'
        New-Item -ItemType File -Path $third -Force | Out-Null
        $threeThrows = $false
        try { [void](Find-PairMsi -Directory $temp) } catch { $threeThrows = $true }
        [void]$checks.Add(@('three MSIs without versions is an error', $threeThrows))

        $settingsPath = Join-Path $temp 'settings.json'
        $sample = "{`n  `"version`": 1,`n  `"theme`": `"system`",`n  `"renderer`": `"auto`",`n  `"dock`": `"kept`"`n}`n"
        [IO.File]::WriteAllText($settingsPath, $sample, (New-Object System.Text.UTF8Encoding($false)))
        Set-SettingsTheme -Path $settingsPath -Theme 'dark'
        $after = [IO.File]::ReadAllText($settingsPath)
        [void]$checks.Add(@('theme edit sets dark and keeps the rest', (($after -eq ($sample -replace '"system"', '"dark"')) -and ((Get-SettingsTheme $settingsPath) -eq 'dark') -and ((Get-StringSha256 $settingsPath).Length -eq 64))))
    } finally {
        Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
    }

    $downgradeLog = 'LaunchConditions: A newer version of TPMS Workbench is already installed. Uninstall it first if you really need to go back to this older version.'
    [void]$checks.Add(@('downgrade with nonzero exit and message is rejected', (Test-DowngradeRejected -ExitCode 1603 -LogText $downgradeLog)))
    [void]$checks.Add(@('downgrade with exit 0 is not treated as rejected', (-not (Test-DowngradeRejected -ExitCode 0 -LogText $downgradeLog))))
    [void]$checks.Add(@('nonzero exit without the message is not a rejection', (-not (Test-DowngradeRejected -ExitCode 1603 -LogText 'some other error'))))

    $pass = New-ReportText -Header @('header') -Lines @('PASS a step') -Failed 0
    [void]$checks.Add(@('report says PASS on zero failures', (($pass -match 'RESULT: PASS \(exit 0\)') -and ($pass -match 'PASS a step'))))
    $fail = New-ReportText -Header @('header') -Lines @('FAIL a step') -Failed 2
    [void]$checks.Add(@('report counts failures', ($fail -match 'RESULT: FAIL \(2 failed, exit 1\)')))

    $failed = 0
    foreach ($check in $checks) {
        if ($check[1]) { $status = 'PASS' } else { $status = 'FAIL'; $failed++ }
        Write-Host ("{0} {1}" -f $status, $check[0])
    }
    Write-Host ("self-test: {0} passed, {1} failed" -f ($checks.Count - $failed), $failed)
    return ($failed -eq 0)
}

# ---------------------------------------------------------------------------
# Self-test / main
# ---------------------------------------------------------------------------

if ($SelfTest) {
    if (Invoke-SelfTest) { exit 0 } else { exit 1 }
}

$ArtifactsDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ArtifactsDir)
if ($OutDir -eq '') {
    $OutDir = Join-Path $ArtifactsDir 'sandbox\upgrade'
} else {
    $OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
}
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

$fromLabel = $FromVersion
$toLabel = $ToVersion
if ($fromLabel -eq '') { $fromLabel = 'auto' }
if ($toLabel -eq '') { $toLabel = 'auto' }
$reportHeader = @(
    'TPMS Workbench upgrade and downgrade test (P0-23)',
    ('date (UTC): ' + [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')),
    ('computer: {0}, user: {1}, PowerShell {2}' -f $env:COMPUTERNAME, $env:USERNAME, $PSVersionTable.PSVersion),
    ('OS: ' + [Environment]::OSVersion.VersionString),
    ('artifacts: ' + $ArtifactsDir),
    ('output: ' + $OutDir),
    ('requested versions: from {0} (N) to {1} (N+1)' -f $fromLabel, $toLabel)
)
foreach ($line in $reportHeader) { Write-Host $line }

Write-Host ''
Write-Host '== step 1: preflight'
if (Test-Administrator) {
    Add-Result 'preflight admin' $true 'running elevated'
} else {
    Add-Result 'preflight admin' $false 'start an elevated PowerShell (run as administrator)'
}

$pair = $null
try {
    $pair = Find-PairMsi -Directory $ArtifactsDir -From $FromVersion -To $ToVersion
    Add-Result 'preflight installers' $true ('N = {0} ({1}), N+1 = {2} ({3})' -f $pair.FromVersion, (Split-Path -Leaf $pair.FromPath), $pair.ToVersion, (Split-Path -Leaf $pair.ToPath))
} catch {
    Add-Result 'preflight installers' $false $_.Exception.Message
}

$arpBefore = @(Get-TpmsArpEntry)
$installDirPresent = Test-Path -LiteralPath $InstallDir
Add-Result 'preflight clean machine' ((-not $installDirPresent) -and ($arpBefore.Count -eq 0)) ('{0} absent: {1}; Apps and Features entries: {2}' -f $InstallDir, (-not $installDirPresent), $arpBefore.Count)

if ($script:Failed -gt 0) {
    Write-Report -Header $reportHeader -Directory $OutDir
    Write-Host ("RESULT: FAIL ({0} failed, exit 1)" -f $script:Failed)
    exit 1
}

$exe = Join-Path $InstallDir 'tpms-app.exe'

Write-Host ''
Write-Host '== step 2: install build N'
$installNLog = Join-Path $OutDir 'install-N.log'
$installNOk = $false
try {
    $installNArgs = @('/i', ('"' + $pair.FromPath + '"'), '/qn', '/norestart', '/l*v', ('"' + $installNLog + '"'))
    $code = Invoke-Process -FilePath 'msiexec.exe' -ArgumentList $installNArgs -TimeoutMs $MsiTimeoutMs -Label 'msiexec /i N'
    $installNOk = ($code -eq 0 -or $code -eq 3010)
    $note = ''
    if ($code -eq 3010) { $note = ' (3010: success, restart required)' }
    Add-Result 'install N' $installNOk ('msiexec /i {0} exit {1}{2}; log {3}' -f $pair.FromVersion, $code, $note, $installNLog)
} catch {
    Add-Result 'install N' $false $_.Exception.Message
}
if (-not $installNOk) {
    Write-Report -Header $reportHeader -Directory $OutDir
    Write-Host ("RESULT: FAIL ({0} failed, exit 1)" -f $script:Failed)
    exit 1
}

$expectedFiles = @('tpms-app.exe', 'LICENSE', 'NOTICE', 'THIRD-PARTY-LICENSES.html')
$missing = @($expectedFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $InstallDir $_) -PathType Leaf) })
Add-Result 'install N files' ($missing.Count -eq 0) ('{0} has {1} (missing: {2})' -f $InstallDir, ($expectedFiles -join ', '), $(if ($missing.Count -eq 0) { 'none' } else { $missing -join ', ' }))

$arp = @(Get-TpmsArpEntry)
if ($arp.Count -eq 1) {
    $arpVersion = Get-PropertyString -Object $arp[0] -Name 'DisplayVersion'
    $arpKey = Get-PropertyString -Object $arp[0] -Name 'PSChildName'
    Add-Result 'install N Apps and Features' ($arpVersion -eq $pair.FromVersion) ("DisplayVersion '{0}' (expected {1}), key {2}" -f $arpVersion, $pair.FromVersion, $arpKey)
} else {
    Add-Result 'install N Apps and Features' $false ('expected 1 entry named {0}, found {1}' -f $ProductName, $arp.Count)
}
$shortcutOk = Test-Path -LiteralPath $ShortcutPath -PathType Leaf
Add-Result 'install N shortcut' $shortcutOk ('{0} present: {1}' -f $ShortcutPath, $shortcutOk)
$assocOk = Test-TpmsAssociation
Add-Result 'install N .tpms association' $assocOk (".tpms -> '{0}' ({1}); open -> '{2}'" -f (Get-RegistryValue -Path $TpmsKey), (Get-RegistryValue -Path $TpmsKey -Name 'Content Type'), (Get-RegistryValue -Path (Join-Path $ProgIdRegKey 'shell\open\command')))

Write-Host ''
Write-Host '== step 3: seed user settings with build N'
$seedOk = $false
try {
    $code = Invoke-AppSmoke -ExePath $exe -TimeoutMs $SmokeTimeoutMs
    $seedOk = ($code -eq 0)
    Add-Result 'run N smoke test' $seedOk ('tpms-app.exe --smoke-test exit {0}' -f $code)
} catch {
    Add-Result 'run N smoke test' $false $_.Exception.Message
}
$settingsThere = Test-Path -LiteralPath $SettingsFile -PathType Leaf
if ($seedOk -and $settingsThere) {
    Set-SettingsTheme -Path $SettingsFile -Theme 'dark'
    $seededTheme = Get-SettingsTheme $SettingsFile
    $seededHash = Get-StringSha256 $SettingsFile
    Copy-Item -LiteralPath $SettingsFile -Destination (Join-Path $OutDir 'settings-after-seed.json') -Force
    Add-Result 'seed settings dark theme' ($seededTheme -eq 'dark') ('theme = {0}; settings.json sha256 {1}; copy settings-after-seed.json' -f $seededTheme, $seededHash)
} else {
    $seededHash = ''
    Add-Result 'seed settings dark theme' $false ('settings.json present: {0}' -f $settingsThere)
}

Write-Host ''
Write-Host '== step 4: upgrade to build N+1 over N'
$upgradeLog = Join-Path $OutDir 'upgrade.log'
$upgradeOk = $false
try {
    $upgradeArgs = @('/i', ('"' + $pair.ToPath + '"'), '/qn', '/norestart', '/l*v', ('"' + $upgradeLog + '"'))
    $code = Invoke-Process -FilePath 'msiexec.exe' -ArgumentList $upgradeArgs -TimeoutMs $MsiTimeoutMs -Label 'msiexec /i N+1'
    $upgradeOk = ($code -eq 0 -or $code -eq 3010)
    $note = ''
    if ($code -eq 3010) { $note = ' (3010: success, restart required)' }
    Add-Result 'upgrade install' $upgradeOk ('msiexec /i {0} over {1} exit {2}{3}; log {4}' -f $pair.ToVersion, $pair.FromVersion, $code, $note, $upgradeLog)
} catch {
    Add-Result 'upgrade install' $false $_.Exception.Message
}
if (-not $upgradeOk) {
    Write-Report -Header $reportHeader -Directory $OutDir
    Write-Host ("RESULT: FAIL ({0} failed, exit 1)" -f $script:Failed)
    exit 1
}

$missingUpgraded = @($expectedFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $InstallDir $_) -PathType Leaf) })
Add-Result 'upgrade files' ($missingUpgraded.Count -eq 0) ('{0} has {1} (missing: {2})' -f $InstallDir, ($expectedFiles -join ', '), $(if ($missingUpgraded.Count -eq 0) { 'none' } else { $missingUpgraded -join ', ' }))

$arp = @(Get-TpmsArpEntry)
if ($arp.Count -eq 1) {
    $arpVersion = Get-PropertyString -Object $arp[0] -Name 'DisplayVersion'
    $arpKey = Get-PropertyString -Object $arp[0] -Name 'PSChildName'
    Add-Result 'upgrade Apps and Features replaced' ($arpVersion -eq $pair.ToVersion) ("one entry, DisplayVersion '{0}' (expected {1}), key {2}" -f $arpVersion, $pair.ToVersion, $arpKey)
} else {
    Add-Result 'upgrade Apps and Features replaced' $false ('expected 1 entry named {0}, found {1}' -f $ProductName, $arp.Count)
}
$shortcutOk = Test-Path -LiteralPath $ShortcutPath -PathType Leaf
Add-Result 'upgrade shortcut' $shortcutOk ('{0} present: {1}' -f $ShortcutPath, $shortcutOk)
$assocOk = Test-TpmsAssociation
Add-Result 'upgrade .tpms association' $assocOk (".tpms -> '{0}' ({1}); open -> '{2}'" -f (Get-RegistryValue -Path $TpmsKey), (Get-RegistryValue -Path $TpmsKey -Name 'Content Type'), (Get-RegistryValue -Path (Join-Path $ProgIdRegKey 'shell\open\command')))

$settingsThere = Test-Path -LiteralPath $SettingsFile -PathType Leaf
if ($settingsThere) {
    Copy-Item -LiteralPath $SettingsFile -Destination (Join-Path $OutDir 'settings-after-upgrade.json') -Force
    $upgradedHash = Get-StringSha256 $SettingsFile
} else {
    $upgradedHash = ''
}
$settingsPreserved = ($settingsThere -and ($seededHash -ne '') -and ($upgradedHash -eq $seededHash) -and ((Get-SettingsTheme $SettingsFile) -eq 'dark'))
Add-Result 'upgrade preserved settings' $settingsPreserved ('settings.json present: {0}; theme: {1}; sha256 unchanged: {2}' -f $settingsThere, (Get-SettingsTheme $SettingsFile), ($seededHash -ne '' -and $upgradedHash -eq $seededHash))

Write-Host ''
Write-Host '== step 5: run build N+1'
$runOk = $false
try {
    $code = Invoke-AppSmoke -ExePath $exe -TimeoutMs $SmokeTimeoutMs
    $runOk = ($code -eq 0)
    Add-Result 'run N+1 smoke test' $runOk ('tpms-app.exe --smoke-test exit {0}' -f $code)
} catch {
    Add-Result 'run N+1 smoke test' $false $_.Exception.Message
}
$logFile = Get-NewestLogFile
$smokeLogged = $false
$logName = 'no log file'
if ($null -ne $logFile) {
    $logName = $logFile.Name
    $logText = Get-Content -LiteralPath $logFile.FullName -Raw
    $smokeLogged = ($null -ne $logText) -and ($logText -match 'smoke test passed')
}
Add-Result 'run N+1 log evidence' ($runOk -and $smokeLogged) ("'smoke test passed' in {0}: {1}" -f $logName, $smokeLogged)
$themeAfterRun = Get-SettingsTheme $SettingsFile
Add-Result 'run N+1 read saved settings' ($themeAfterRun -eq 'dark') ("theme after run: '{0}' (expected dark)" -f $themeAfterRun)

Write-Host ''
Write-Host '== step 6: downgrade attempt (build N over N+1)'
$downgradeLog = Join-Path $OutDir 'downgrade.log'
try {
    $downgradeArgs = @('/i', ('"' + $pair.FromPath + '"'), '/qn', '/norestart', '/l*v', ('"' + $downgradeLog + '"'))
    $code = Invoke-Process -FilePath 'msiexec.exe' -ArgumentList $downgradeArgs -TimeoutMs $MsiTimeoutMs -Label 'msiexec /i N (downgrade)'
    $downgradeText = ''
    if (Test-Path -LiteralPath $downgradeLog -PathType Leaf) {
        $downgradeText = [IO.File]::ReadAllText($downgradeLog)
    }
    $rejected = Test-DowngradeRejected -ExitCode $code -LogText $downgradeText
    Add-Result 'downgrade refused' $rejected ("msiexec /i {0} exit {1}; log has '{2}': {3}" -f $pair.FromVersion, $code, $DowngradeMessage, ($downgradeText -match [regex]::Escape($DowngradeMessage)))
} catch {
    Add-Result 'downgrade refused' $false $_.Exception.Message
}

$arp = @(Get-TpmsArpEntry)
if ($arp.Count -eq 1) {
    $arpVersion = Get-PropertyString -Object $arp[0] -Name 'DisplayVersion'
    Add-Result 'downgrade left N+1 installed' ($arpVersion -eq $pair.ToVersion) ("one entry, DisplayVersion '{0}' (expected {1})" -f $arpVersion, $pair.ToVersion)
} else {
    Add-Result 'downgrade left N+1 installed' $false ('expected 1 entry named {0}, found {1}' -f $ProductName, $arp.Count)
}
$filesAfterDowngrade = @($expectedFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $InstallDir $_) -PathType Leaf) })
Add-Result 'downgrade left files' ($filesAfterDowngrade.Count -eq 0) ('{0} intact: {1}' -f $InstallDir, ($filesAfterDowngrade.Count -eq 0))
if (Test-Path -LiteralPath $SettingsFile -PathType Leaf) {
    Copy-Item -LiteralPath $SettingsFile -Destination (Join-Path $OutDir 'settings-after-downgrade.json') -Force
    $downgradeHash = Get-StringSha256 $SettingsFile
} else {
    $downgradeHash = ''
}
Add-Result 'downgrade preserved settings' (($seededHash -ne '') -and ($downgradeHash -eq $seededHash)) ('settings.json sha256 unchanged: {0}; theme: {1}' -f ($seededHash -ne '' -and $downgradeHash -eq $seededHash), (Get-SettingsTheme $SettingsFile))

Write-Host ''
Write-Host '== step 7: uninstall build N+1'
$uninstallLog = Join-Path $OutDir 'uninstall.log'
$uninstallOk = $false
try {
    $uninstallArgs = @('/x', ('"' + $pair.ToPath + '"'), '/qn', '/norestart', '/l*v', ('"' + $uninstallLog + '"'))
    $code = Invoke-Process -FilePath 'msiexec.exe' -ArgumentList $uninstallArgs -TimeoutMs $MsiTimeoutMs -Label 'msiexec /x N+1'
    $uninstallOk = ($code -eq 0 -or $code -eq 3010)
    $note = ''
    if ($code -eq 3010) { $note = ' (3010: success, restart required)' }
    Add-Result 'uninstall N+1' $uninstallOk ('msiexec /x {0} exit {1}{2}; log {3}' -f $pair.ToVersion, $code, $note, $uninstallLog)
} catch {
    Add-Result 'uninstall N+1' $false $_.Exception.Message
}

$folderGone = -not (Test-Path -LiteralPath $InstallDir)
Add-Result 'uninstall folder removed' $folderGone ('{0} absent: {1}' -f $InstallDir, $folderGone)
$arpLeft = @(Get-TpmsArpEntry)
Add-Result 'uninstall Apps and Features removed' ($arpLeft.Count -eq 0) ('remaining entries named {0}: {1}' -f $ProductName, $arpLeft.Count)
$shortcutGone = -not (Test-Path -LiteralPath $ShortcutPath)
Add-Result 'uninstall shortcut removed' $shortcutGone ('{0} absent: {1}' -f $ShortcutPath, $shortcutGone)
$extLeft = Test-Path -LiteralPath $TpmsKey
$progIdLeft = Test-Path -LiteralPath $ProgIdRegKey
Add-Result 'uninstall .tpms association removed' ((-not $extLeft) -and (-not $progIdLeft)) ('.tpms absent: {0}; ProgId absent: {1}' -f (-not $extLeft), (-not $progIdLeft))
$roamingKept = Test-Path -LiteralPath $RoamingData
$localKept = Test-Path -LiteralPath $LocalData
$settingsKept = (Test-Path -LiteralPath $SettingsFile -PathType Leaf) -and ((Get-SettingsTheme $SettingsFile) -eq 'dark')
Add-Result 'silent uninstall kept user data' ($roamingKept -and $localKept -and $settingsKept) ('%APPDATA%\TPMSWorkbench kept: {0}; %LOCALAPPDATA%\TPMSWorkbench kept: {1}; settings.json kept with dark theme: {2}' -f $roamingKept, $localKept, $settingsKept)

$evidenceDir = Join-Path $OutDir 'app'
New-Item -ItemType Directory -Path $evidenceDir -Force | Out-Null
if (Test-Path -LiteralPath $LogDir -PathType Container) {
    Copy-Item -Path (Join-Path $LogDir '*.log') -Destination $evidenceDir -Force -ErrorAction SilentlyContinue
}
if (Test-Path -LiteralPath $SettingsFile -PathType Leaf) {
    Copy-Item -LiteralPath $SettingsFile -Destination (Join-Path $evidenceDir 'settings.json') -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Report -Header $reportHeader -Directory $OutDir
if ($script:Failed -eq 0) {
    Write-Host 'RESULT: PASS (exit 0)'
    if ($ShutdownOnPass) {
        Write-Host 'shutting down the sandbox'
        & shutdown.exe /s /t 0
    }
    exit 0
}
Write-Host ("RESULT: FAIL ({0} failed, exit 1)" -f $script:Failed)
exit 1
