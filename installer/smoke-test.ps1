# SPDX-License-Identifier: Apache-2.0
<#
.SYNOPSIS
    Clean-machine lifecycle test for the TPMS Workbench MSI (P0-22).

.DESCRIPTION
    Runs as administrator inside a fresh Windows Sandbox (or on a clean VM checkpoint)
    and walks the installed product through its whole life:

      1. preflight  pick the single TPMS-Workbench-*-x64.msi in -ArtifactsDir and confirm
                    the machine has no TPMS Workbench installation yet
      2. install    msiexec /i <msi> /qn /norestart /l*v install.log
      3. verify     the four program files, the Apps and Features entry and its version,
                    the Start Menu shortcut and the .tpms file association
      4. smoke      run the installed tpms-app.exe --smoke-test (must exit 0) and check
                    that the app wrote its settings and a "smoke test passed" log line
      5. uninstall  msiexec /x <msi> /qn /norestart /l*v uninstall.log
      6. cleanup    the program folder, Apps and Features entry, shortcut and .tpms
                    association are gone, while the silent uninstall kept the settings
                    and logs the smoke run created

    Every step prints PASS or FAIL and is also written to <OutDir>\smoke-test-report.txt
    together with the two MSI logs and copies of the app's settings and logs, because
    OutDir is in a mapped folder the host can read. The process exit code is 0 when every
    step passed and 1 otherwise. The script never needs the network.

    -SelfTest exercises the helpers (MSI discovery, version parsing, report text,
    registry reader) without changing the machine and exits 0 or 1.

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File installer\smoke-test.ps1 -ArtifactsDir C:\TPMS\dist -OutDir C:\TPMS\dist\sandbox

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File installer\smoke-test.ps1 -SelfTest
#>
[CmdletBinding()]
param(
    [string]$ArtifactsDir = 'C:\TPMS\dist',
    [string]$OutDir = '',
    [string]$Msi = '',
    [switch]$ShutdownOnPass,
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$ProductName = 'TPMS Workbench'
$ProgIdName = 'TPMSWorkbench.Document'
$SmokeTimeoutMs = 120000
$MsiTimeoutMs = 300000

$InstallDir = Join-Path $env:ProgramFiles $ProductName
$ShortcutPath = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\TPMS Workbench\TPMS Workbench.lnk'
$RoamingData = Join-Path $env:APPDATA 'TPMSWorkbench'
$LocalData = Join-Path $env:LOCALAPPDATA 'TPMSWorkbench'
$SettingsFile = Join-Path $RoamingData 'config\settings.json'
$LogDir = Join-Path $LocalData 'logs'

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

function Find-Installer {
    param([string]$Directory, [string]$Explicit = '')
    if ($Explicit -ne '') {
        if ([IO.Path]::IsPathRooted($Explicit)) { $path = $Explicit } else { $path = Join-Path $Directory $Explicit }
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "MSI not found: $path" }
        if ($null -eq (Get-MsiVersion (Split-Path -Leaf $path))) {
            throw "not a TPMS-Workbench-<version>-x64.msi name: $path"
        }
        return $path
    }
    if (-not (Test-Path -LiteralPath $Directory -PathType Container)) {
        throw "artifacts folder not found: $Directory"
    }
    $found = @(Get-ChildItem -LiteralPath $Directory -Filter 'TPMS-Workbench-*-x64.msi' -File | Sort-Object Name)
    if ($found.Count -eq 0) {
        throw "no TPMS-Workbench-*-x64.msi in $Directory (run cargo xtask dist first)"
    }
    if ($found.Count -gt 1) {
        $names = ($found | ForEach-Object { $_.Name }) -join ', '
        throw "several MSIs in ${Directory}: $names; pass -Msi <file name> to pick one"
    }
    if ($null -eq (Get-MsiVersion $found[0].Name)) {
        throw "unexpected MSI file name: $($found[0].Name); expected TPMS-Workbench-<version>-x64.msi"
    }
    return $found[0].FullName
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
    $path = Join-Path $Directory 'smoke-test-report.txt'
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

function Invoke-SelfTest {
    $checks = New-Object System.Collections.ArrayList
    [void]$checks.Add(@('version is read from a release MSI name', ((Get-MsiVersion 'TPMS-Workbench-0.2.0-x64.msi') -eq '0.2.0')))
    [void]$checks.Add(@('version accepts a single field', ((Get-MsiVersion 'TPMS-Workbench-1-x64.msi') -eq '1')))
    [void]$checks.Add(@('names without a version are rejected', ($null -eq (Get-MsiVersion 'TPMS-Workbench-x64.msi'))))
    [void]$checks.Add(@('portable ZIP names are rejected', ($null -eq (Get-MsiVersion 'TPMS-Workbench-0.0.0-x64-portable.zip'))))

    $temp = Join-Path ([IO.Path]::GetTempPath()) ('tpms-smoke-selftest-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $temp -Force | Out-Null
    try {
        $emptyThrows = $false
        try { [void](Find-Installer -Directory $temp) } catch { $emptyThrows = $true }
        [void]$checks.Add(@('no MSI is an error', $emptyThrows))

        $first = Join-Path $temp 'TPMS-Workbench-0.0.0-x64.msi'
        New-Item -ItemType File -Path $first -Force | Out-Null
        [void]$checks.Add(@('a single MSI is picked automatically', ((Find-Installer -Directory $temp) -eq $first)))

        $second = Join-Path $temp 'TPMS-Workbench-0.2.0-x64.msi'
        New-Item -ItemType File -Path $second -Force | Out-Null
        $severalThrow = $false
        try { [void](Find-Installer -Directory $temp) } catch { $severalThrow = $true }
        [void]$checks.Add(@('several MSIs need -Msi', $severalThrow))
        [void]$checks.Add(@('-Msi picks one of several', ((Find-Installer -Directory $temp -Explicit 'TPMS-Workbench-0.2.0-x64.msi') -eq $second)))

        $bogusThrows = $false
        try { [void](Find-Installer -Directory $temp -Explicit 'other.msi') } catch { $bogusThrows = $true }
        [void]$checks.Add(@('-Msi rejects a non-TPMS name', $bogusThrows))
    } finally {
        Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
    }

    $pass = New-ReportText -Header @('header') -Lines @('PASS a step') -Failed 0
    [void]$checks.Add(@('report says PASS on zero failures', (($pass -match 'RESULT: PASS \(exit 0\)') -and ($pass -match 'PASS a step'))))
    $fail = New-ReportText -Header @('header') -Lines @('FAIL a step') -Failed 2
    [void]$checks.Add(@('report counts failures', ($fail -match 'RESULT: FAIL \(2 failed, exit 1\)')))

    $programFiles = Get-RegistryValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion' -Name 'ProgramFilesDir'
    $hasProgramFiles = ([string]$programFiles).Length -gt 0
    [void]$checks.Add(@('registry reader finds ProgramFilesDir', $hasProgramFiles))
    [void]$checks.Add(@('registry reader tolerates a missing value', ($null -eq (Get-RegistryValue -Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion' -Name 'NoSuchTpmsValue'))))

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
    $OutDir = Join-Path $ArtifactsDir 'sandbox'
} else {
    $OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
}
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

$reportHeader = @(
    'TPMS Workbench clean-machine lifecycle test (P0-22)',
    ('date (UTC): ' + [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')),
    ('computer: {0}, user: {1}, PowerShell {2}' -f $env:COMPUTERNAME, $env:USERNAME, $PSVersionTable.PSVersion),
    ('OS: ' + [Environment]::OSVersion.VersionString),
    ('artifacts: ' + $ArtifactsDir),
    ('output: ' + $OutDir)
)
foreach ($line in $reportHeader) { Write-Host $line }

Write-Host ''
Write-Host '== step 1: preflight'
if (Test-Administrator) {
    Add-Result 'preflight admin' $true 'running elevated'
} else {
    Add-Result 'preflight admin' $false 'start an elevated PowerShell (run as administrator)'
}

$msiPath = $null
$version = ''
try {
    $msiPath = Find-Installer -Directory $ArtifactsDir -Explicit $Msi
    $version = Get-MsiVersion (Split-Path -Leaf $msiPath)
    Add-Result 'preflight installer' $true ('{0} (version {1})' -f (Split-Path -Leaf $msiPath), $version)
} catch {
    Add-Result 'preflight installer' $false $_.Exception.Message
}

$arpBefore = @(Get-TpmsArpEntry)
$installDirPresent = Test-Path -LiteralPath $InstallDir
Add-Result 'preflight clean machine' ((-not $installDirPresent) -and ($arpBefore.Count -eq 0)) ('{0} absent: {1}; Apps and Features entries: {2}' -f $InstallDir, (-not $installDirPresent), $arpBefore.Count)

if ($script:Failed -gt 0) {
    Write-Report -Header $reportHeader -Directory $OutDir
    Write-Host ("RESULT: FAIL ({0} failed, exit 1)" -f $script:Failed)
    exit 1
}

Write-Host ''
Write-Host '== step 2: install silently'
$installLog = Join-Path $OutDir 'install.log'
$installOk = $false
try {
    $installArgs = @('/i', ('"' + $msiPath + '"'), '/qn', '/norestart', '/l*v', ('"' + $installLog + '"'))
    $code = Invoke-Process -FilePath 'msiexec.exe' -ArgumentList $installArgs -TimeoutMs $MsiTimeoutMs -Label 'msiexec /i'
    $installOk = ($code -eq 0 -or $code -eq 3010)
    $note = ''
    if ($code -eq 3010) { $note = ' (3010: success, restart required)' }
    Add-Result 'install' $installOk ('msiexec /i exit {0}{1}; log {2}' -f $code, $note, $installLog)
} catch {
    Add-Result 'install' $false $_.Exception.Message
}
if (-not $installOk) {
    Write-Report -Header $reportHeader -Directory $OutDir
    Write-Host ("RESULT: FAIL ({0} failed, exit 1)" -f $script:Failed)
    exit 1
}

Write-Host ''
Write-Host '== step 3: verify the install'
$expectedFiles = @('tpms-app.exe', 'LICENSE', 'NOTICE', 'THIRD-PARTY-LICENSES.html')
$missing = @($expectedFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $InstallDir $_) -PathType Leaf) })
if ($missing.Count -eq 0) {
    Add-Result 'install files' $true ('{0} has {1}' -f $InstallDir, ($expectedFiles -join ', '))
} else {
    Add-Result 'install files' $false ('missing under {0}: {1}' -f $InstallDir, ($missing -join ', '))
}

$arp = @(Get-TpmsArpEntry)
if ($arp.Count -eq 1) {
    $entry = $arp[0]
    $arpName = Get-PropertyString -Object $entry -Name 'DisplayName'
    $arpVersion = Get-PropertyString -Object $entry -Name 'DisplayVersion'
    $arpKey = Get-PropertyString -Object $entry -Name 'PSChildName'
    Add-Result 'Apps and Features entry' ($arpVersion -eq $version) ("DisplayName '{0}', DisplayVersion '{1}' (expected {2}), key {3}" -f $arpName, $arpVersion, $version, $arpKey)
} else {
    Add-Result 'Apps and Features entry' $false ('expected 1 entry named {0}, found {1}' -f $ProductName, $arp.Count)
}

$shortcutOk = Test-Path -LiteralPath $ShortcutPath -PathType Leaf
Add-Result 'Start Menu shortcut' $shortcutOk ('{0} present: {1}' -f $ShortcutPath, $shortcutOk)

$tpmsKey = 'HKLM:\SOFTWARE\Classes\.tpms'
$progIdRegKey = 'HKLM:\SOFTWARE\Classes\' + $ProgIdName
$registeredProgId = Get-RegistryValue -Path $tpmsKey
$contentType = Get-RegistryValue -Path $tpmsKey -Name 'Content Type'
$openCommand = Get-RegistryValue -Path (Join-Path $progIdRegKey 'shell\open\command')
$expectedOpen = '"' + (Join-Path $InstallDir 'tpms-app.exe') + '" "%1"'
$assocOk = ($registeredProgId -eq $ProgIdName) -and ($contentType -eq 'application/x-tpms') -and ($openCommand -eq $expectedOpen)
Add-Result '.tpms association' $assocOk (".tpms -> '{0}' ({1}); open -> '{2}'" -f $registeredProgId, $contentType, $openCommand)

Write-Host ''
Write-Host '== step 4: launch the smoke test'
$exe = Join-Path $InstallDir 'tpms-app.exe'
$launchOk = $false
try {
    $code = Invoke-Process -FilePath $exe -ArgumentList @('--smoke-test') -TimeoutMs $SmokeTimeoutMs -Label 'tpms-app.exe --smoke-test'
    $launchOk = ($code -eq 0)
    Add-Result 'smoke launch' $launchOk ('tpms-app.exe --smoke-test exit {0}' -f $code)
} catch {
    Add-Result 'smoke launch' $false $_.Exception.Message
}

$settingsOk = Test-Path -LiteralPath $SettingsFile -PathType Leaf
$logFile = $null
if (Test-Path -LiteralPath $LogDir -PathType Container) {
    $logFile = Get-ChildItem -LiteralPath $LogDir -Filter 'tpms-workbench.*.log' -File | Sort-Object LastWriteTime -Descending | Select-Object -First 1
}
$smokeLogged = $false
$logName = 'no log file'
if ($null -ne $logFile) {
    $logName = $logFile.Name
    $logText = Get-Content -LiteralPath $logFile.FullName -Raw
    $smokeLogged = ($null -ne $logText) -and ($logText -match 'smoke test passed')
}
Add-Result 'smoke evidence' ($launchOk -and $settingsOk -and $smokeLogged) ("settings.json present: {0}; 'smoke test passed' in {1}: {2}" -f $settingsOk, $logName, $smokeLogged)

$evidenceDir = Join-Path $OutDir 'app'
New-Item -ItemType Directory -Path $evidenceDir -Force | Out-Null
if (Test-Path -LiteralPath $LogDir -PathType Container) {
    Copy-Item -Path (Join-Path $LogDir '*.log') -Destination $evidenceDir -Force -ErrorAction SilentlyContinue
}
if (Test-Path -LiteralPath $SettingsFile -PathType Leaf) {
    Copy-Item -LiteralPath $SettingsFile -Destination (Join-Path $evidenceDir 'settings.json') -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host '== step 5: uninstall silently'
$uninstallLog = Join-Path $OutDir 'uninstall.log'
$uninstallOk = $false
try {
    $uninstallArgs = @('/x', ('"' + $msiPath + '"'), '/qn', '/norestart', '/l*v', ('"' + $uninstallLog + '"'))
    $code = Invoke-Process -FilePath 'msiexec.exe' -ArgumentList $uninstallArgs -TimeoutMs $MsiTimeoutMs -Label 'msiexec /x'
    $uninstallOk = ($code -eq 0 -or $code -eq 3010)
    $note = ''
    if ($code -eq 3010) { $note = ' (3010: success, restart required)' }
    Add-Result 'uninstall' $uninstallOk ('msiexec /x exit {0}{1}; log {2}' -f $code, $note, $uninstallLog)
} catch {
    Add-Result 'uninstall' $false $_.Exception.Message
}

Write-Host ''
Write-Host '== step 6: verify the uninstall'
$folderGone = -not (Test-Path -LiteralPath $InstallDir)
Add-Result 'uninstall folder removed' $folderGone ('{0} absent: {1}' -f $InstallDir, $folderGone)

$arpLeft = @(Get-TpmsArpEntry)
Add-Result 'uninstall Apps and Features removed' ($arpLeft.Count -eq 0) ('remaining entries named {0}: {1}' -f $ProductName, $arpLeft.Count)

$shortcutGone = -not (Test-Path -LiteralPath $ShortcutPath)
Add-Result 'uninstall shortcut removed' $shortcutGone ('{0} absent: {1}' -f $ShortcutPath, $shortcutGone)

$extLeft = Test-Path -LiteralPath $tpmsKey
$progIdLeft = Test-Path -LiteralPath $progIdRegKey
Add-Result 'uninstall .tpms association removed' ((-not $extLeft) -and (-not $progIdLeft)) ('.tpms absent: {0}; ProgId absent: {1}' -f (-not $extLeft), (-not $progIdLeft))

$roamingKept = Test-Path -LiteralPath $RoamingData
$localKept = Test-Path -LiteralPath $LocalData
Add-Result 'silent uninstall kept user data' ($roamingKept -and $localKept) ('%APPDATA%\TPMSWorkbench kept: {0}; %LOCALAPPDATA%\TPMSWorkbench kept: {1}' -f $roamingKept, $localKept)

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
