<#
.SYNOPSIS
Install/upgrade Linux EasyTier Pro nodes sequentially over SSH from Windows/PowerShell.
.EXAMPLE
.\install-pro-fleet.ps1 -Inventory .\nodes.csv -WebUrl 'wss://controller.example/ws/user' -Check
.EXAMPLE
.\install-pro-fleet.ps1 -Inventory .\nodes.csv -PackageDirectory .\packages
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Inventory,
    [string]$WebUrl = '',
    [ValidatePattern('^(latest|[A-Za-z0-9][A-Za-z0-9._-]*)$')][string]$Version = 'latest',
    [ValidatePattern('^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$')][string]$Repository = 'yinpengfei/easytier-pro',
    [string]$PackageDirectory = '',
    [string]$CacheDirectory = (Join-Path $PSScriptRoot '..\outputs\pro-install-cache'),
    [string]$ResultFile = '',
    [switch]$Check,
    [switch]$ContinueOnError
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

function Get-Cell($Row, [string]$Name, [string]$Default = '') {
    if ($Row.PSObject.Properties.Name -contains $Name -and -not [string]::IsNullOrWhiteSpace($Row.$Name)) {
        return ([string]$Row.$Name).Trim()
    }
    return $Default
}
function Quote-Sh([string]$Value) {
    # POSIX shell single-quote escaping. Never concatenate unquoted CSV values.
    $replacement = "'" + '"' + "'" + '"' + "'"
    return "'" + $Value.Replace("'", $replacement) + "'"
}
function Run-Native([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed (exit $LASTEXITCODE)." }
}
function Download([string]$Url, [string]$Destination) {
    $part = "$Destination.part"
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $part -Headers @{ 'User-Agent' = 'EasyTier-Pro-Installer' }
        Move-Item -LiteralPath $part -Destination $Destination -Force
    } finally {
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Force }
    }
}
function Get-Package([string]$Arch) {
    $asset = "easytier-pro-linux-$Arch.tar.gz"
    if ($PackageDirectory) {
        $path = Join-Path $PackageDirectory $asset
    } else {
        if ($Version -eq 'latest') {
            # Resolve once for the entire fleet; every host gets the same release.
            $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repository/releases/latest" -Headers @{ 'User-Agent' = 'EasyTier-Pro-Installer' }
            if ($release.tag_name -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]*$') { throw 'Invalid release tag returned by GitHub.' }
            $script:Version = $release.tag_name
        }
        $folder = Join-Path $CacheDirectory $Version
        New-Item -ItemType Directory -Path $folder -Force | Out-Null
        $path = Join-Path $folder $asset
        if (-not (Test-Path -LiteralPath $path) -or -not (Test-Path -LiteralPath "$path.sha256")) {
            Write-Host "Downloading $asset ($Version) once for the fleet..."
            Download "https://github.com/$Repository/releases/download/$Version/$asset" $path
            Download "https://github.com/$Repository/releases/download/$Version/$asset.sha256" "$path.sha256"
        }
    }
    if (-not (Test-Path -LiteralPath $path) -or -not (Test-Path -LiteralPath "$path.sha256")) {
        throw "Package or checksum missing: $path"
    }
    $expected = ((Get-Content -LiteralPath "$path.sha256" -TotalCount 1) -split '\s+')[0]
    if ($expected -notmatch '^[A-Fa-f0-9]{64}$') { throw "Invalid checksum: $path.sha256" }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -ne $expected) { throw "SHA-256 mismatch: $path" }
    return (Resolve-Path -LiteralPath $path).Path
}

foreach ($tool in @('ssh', 'scp')) { Get-Command $tool -ErrorAction Stop | Out-Null }
$installer = Join-Path $PSScriptRoot 'install-pro.sh'
if (-not (Test-Path -LiteralPath $installer)) { throw 'Keep install-pro.sh next to this script.' }
$nodes = @(Import-Csv -LiteralPath $Inventory)
if ($nodes.Count -eq 0) { throw 'The inventory is empty.' }
# Validate the entire inventory before making any remote changes.
foreach ($node in $nodes) {
    $hostName = Get-Cell $node Host
    if ($hostName -notmatch '^[A-Za-z0-9][A-Za-z0-9._-]*$') { throw "Invalid SSH Host/alias: $hostName" }
    foreach ($field in @('User', 'Service')) {
        $value = Get-Cell $node $field
        if ($value -and $value -notmatch '^[A-Za-z0-9_.@-]+$') { throw "Invalid $field for $hostName" }
    }
    $keyAlias = Get-Cell $node HostKeyAlias
    if ($keyAlias -and $keyAlias -notmatch '^[A-Za-z0-9_.@:\[\]-]+$') { throw "Invalid HostKeyAlias for $hostName" }
    $portText = Get-Cell $node Port
    if ($portText -and ($portText -notmatch '^\d{1,5}$' -or [int]$portText -lt 1 -or [int]$portText -gt 65535)) { throw "Invalid Port for $hostName" }
    $jump = Get-Cell $node ProxyJump
    if ($jump -and $jump -notmatch '^[A-Za-z0-9_.@,:\[\]-]+$') { throw "Invalid ProxyJump for $hostName" }
    $binDir = Get-Cell $node BinDir
    if ($binDir -and $binDir -notmatch '^/[A-Za-z0-9/._-]+$') { throw "Invalid BinDir for $hostName" }
}
if (-not $ResultFile) {
    $ResultFile = Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $Inventory).Path) ("install-results-{0}.csv" -f (Get-Date -Format 'yyyyMMdd-HHmmss'))
}
$results = [System.Collections.Generic.List[object]]::new()
$failed = $false
foreach ($node in $nodes) {
    $hostName = Get-Cell $node Host
    $label = Get-Cell $node Name $hostName
    $userName = Get-Cell $node User
    $destination = if ($userName) { "$userName@$hostName" } else { $hostName }
    $sshOptions = @('-o', 'BatchMode=yes', '-o', 'ConnectTimeout=10', '-o', 'StrictHostKeyChecking=yes', '-o', 'ServerAliveInterval=10', '-o', 'ServerAliveCountMax=3')
    $scpOptions = @('-O', '-q', '-C') + $sshOptions
    $portText = Get-Cell $node Port
    if ($portText) { $sshOptions += @('-p', $portText); $scpOptions += @('-P', $portText) }
    $jump = Get-Cell $node ProxyJump
    if ($jump) { $sshOptions += @('-J', $jump); $scpOptions += @('-J', $jump) }
    $keyAlias = Get-Cell $node HostKeyAlias
    if ($keyAlias) { $sshOptions += @('-o', "HostKeyAlias=$keyAlias"); $scpOptions += @('-o', "HostKeyAlias=$keyAlias") }
    $remoteDir = "/tmp/easytier-pro-install-$([guid]::NewGuid().ToString('N'))"
    $created = $false
    try {
        Write-Host "[$($results.Count + 1)/$($nodes.Count)] $label : checking SSH/platform..."
        $platform = @(& ssh @sshOptions $destination 'uname -sm')
        if ($LASTEXITCODE -ne 0) { throw 'SSH failed. Verify the SSH key, known_hosts, port and network.' }
        $platformText = ($platform -join ' ').Trim()
        switch -Regex ($platformText) {
            '^Linux (x86_64|amd64)$' { $arch = 'x86_64'; break }
            '^Linux (aarch64|arm64)$' { $arch = 'aarch64'; break }
            default { throw "Unsupported node platform: $platformText" }
        }
        $nodeWebUrl = Get-Cell $node WebUrl $WebUrl
        $options = @('--version', $Version)
        foreach ($pair in @(@('Service', '--service'), @('BinDir', '--bin-dir'), @('HostName', '--hostname'))) {
            $value = Get-Cell $node $pair[0]
            if ($value) { $options += @($pair[1], $value) }
        }
        if ($nodeWebUrl) { $options += @('--web-url', $nodeWebUrl) }
        if ($Check) { $options += '--check' }
        # Always inspect before downloading/restarting. sudo -n never asks for a password.
        Run-Native ssh ($sshOptions + @($destination, "umask 077; mkdir $(Quote-Sh $remoteDir)"))
        $created = $true
        Run-Native scp ($scpOptions + @($installer, "${destination}:$remoteDir/install-pro.sh"))
        $prefix = 'if [ "$(id -u)" -eq 0 ]; then exec sh "$@"; else exec sudo -n sh "$@"; fi'
        $argsText = ($options | ForEach-Object { Quote-Sh $_ }) -join ' '
        $command = "sh -c $(Quote-Sh $prefix) sh $(Quote-Sh "$remoteDir/install-pro.sh") $argsText"
        if (-not $Check) {
            $inspectArgs = $argsText + ' --check'
            Run-Native ssh ($sshOptions + @($destination, "sh -c $(Quote-Sh $prefix) sh $(Quote-Sh "$remoteDir/install-pro.sh") $inspectArgs"))
            $package = Get-Package $arch
            Run-Native scp ($scpOptions + @($package, "$package.sha256", "${destination}:$remoteDir/"))
            $command += ' --package-dir ' + (Quote-Sh $remoteDir)
        }
        Write-Host "$label : $(if ($Check) { 'inspect only' } else { 'installing/upgrading; retaining configuration' })"
        Run-Native ssh ($sshOptions + @($destination, $command))
        $results.Add([pscustomobject]@{ Name = $label; Host = $hostName; Status = $(if ($Check) { 'CHECK_OK' } else { 'OK' }); Detail = '' })
    } catch {
        $failed = $true
        $message = $_.Exception.Message
        # Do not print URLs/credentials or the full remote command.
        Write-Warning "$label failed: $message"
        $results.Add([pscustomobject]@{ Name = $label; Host = $hostName; Status = 'FAILED'; Detail = $message })
    } finally {
        if ($created) {
            # This path is a constant prefix plus a locally generated GUID.
            $cleanup = 'if [ "$(id -u)" -eq 0 ]; then rm -rf ' + (Quote-Sh $remoteDir) + '; else sudo -n rm -rf ' + (Quote-Sh $remoteDir) + '; fi'
            & ssh @sshOptions $destination $cleanup 2>$null
        }
        $results | Export-Csv -LiteralPath $ResultFile -NoTypeInformation -Encoding UTF8
    }
    if ($failed -and -not $ContinueOnError) { Write-Warning 'Stopped after the first failure; remaining nodes were not changed.'; break }
}
$results | Format-Table -AutoSize
Write-Host "Result file: $ResultFile"
if ($failed) { exit 1 }
