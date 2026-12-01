[CmdletBinding()]
param(
    [string]$Inventory = (Join-Path $PSScriptRoot 'nodes.csv'),
    [string]$WebUrl = '',
    [switch]$Check,
    [switch]$ContinueOnError
)
$ErrorActionPreference = 'Stop'
$runner = Join-Path $PSScriptRoot 'install-pro-fleet.ps1'
$packages = Join-Path $PSScriptRoot 'packages'
$arguments = @{ Inventory = $Inventory; WebUrl = $WebUrl; Check = $Check; ContinueOnError = $ContinueOnError }
if (Test-Path -LiteralPath $packages) { $arguments.PackageDirectory = $packages }
& $runner @arguments
