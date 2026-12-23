<#
  Gera o manifesto do winget (3 arquivos YAML) para uma versão JÁ PUBLICADA no GitHub.
  O hash vem do próprio GitHub (campo digest do arquivo do release), então o manifesto sempre
  descreve exatamente o arquivo que as pessoas baixam.

  Uso:   powershell -ExecutionPolicy Bypass -File winget\make-manifest.ps1 -Version 0.1.1
  Saída: winget\manifests\p\PEDROTXSERVICES\Sensoryx\<versão>\  (copie essa pasta para um fork do
         microsoft/winget-pkgs, na mesma estrutura, e abra o pull request; veja winget\README.md)
#>
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [string]$Repo = 'xpedrotx/Sensoryx',
  [string]$OutRoot = (Join-Path $PSScriptRoot 'manifests')
)
$ErrorActionPreference = 'Stop'
$Id = 'PEDROTXSERVICES.Sensoryx'
$rel = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/tags/v$Version" -Headers @{ 'User-Agent' = 'sensoryx-winget'; Accept = 'application/vnd.github+json' }
if ($rel.draft -or $rel.prerelease) { throw "O release v$Version é rascunho ou pré-lançamento." }
$asset = $rel.assets | Where-Object { $_.name -eq "SensoryxSetup-$Version.exe" } | Select-Object -First 1
if (-not $asset) { throw "Arquivo SensoryxSetup-$Version.exe não encontrado no release v$Version." }
if (-not $asset.digest -or $asset.digest -notmatch '^sha256:([0-9a-f]{64})$') { throw 'O GitHub não informou o SHA-256 do arquivo.' }
$sha = $Matches[1].ToUpper()
$date = ([datetime]$rel.published_at).ToString('yyyy-MM-dd')

$dir = Join-Path $OutRoot "p\PEDROTXSERVICES\Sensoryx\$Version"
New-Item -ItemType Directory -Force $dir | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding($false)
$schema = '1.6.0'

$yVersion = @"
PackageIdentifier: $Id
PackageVersion: $Version
DefaultLocale: pt-BR
ManifestType: version
ManifestVersion: $schema
"@

$yInstaller = @"
PackageIdentifier: $Id
PackageVersion: $Version
InstallerLocale: pt-BR
MinimumOSVersion: 10.0.22000.0
InstallerType: inno
Scope: machine
InstallModes:
- interactive
- silent
- silentWithProgress
ElevationRequirement: elevationRequired
UpgradeBehavior: install
ReleaseDate: $date
Installers:
- Architecture: x64
  InstallerUrl: $($asset.browser_download_url)
  InstallerSha256: $sha
ManifestType: installer
ManifestVersion: $schema
"@

$yLocale = @"
PackageIdentifier: $Id
PackageVersion: $Version
PackageLocale: pt-BR
Publisher: PEDROTX SERVICES
PublisherUrl: https://github.com/xpedrotx
PublisherSupportUrl: https://github.com/$Repo/issues
PackageName: Sensoryx
PackageUrl: https://sensoryx.com.br
License: MIT
LicenseUrl: https://github.com/$Repo/blob/main/LICENSE
Copyright: Copyright (c) 2026 PEDROTX SERVICES
ShortDescription: Temperatura de CPU e GPU, FPS e bateria dos periféricos na barra de tarefas do Windows 11.
Description: Monitor leve, escrito em Rust, que mostra ao lado da bandeja do sistema a temperatura da CPU (Intel e AMD) e da GPU (NVIDIA e AMD), o FPS do app em primeiro plano e a bateria de mouse, teclado e headset Logitech. Inclui um painel de benchmark que aparece sobre os jogos com um atalho de teclado. Sem telemetria.
Moniker: sensoryx
Tags:
- fps
- monitor
- bateria
- barra-de-tarefas
- temperatura
- gpu
- cpu
- logitech
ReleaseNotesUrl: https://github.com/$Repo/releases/tag/v$Version
ManifestType: defaultLocale
ManifestVersion: $schema
"@

[IO.File]::WriteAllText((Join-Path $dir "$Id.yaml"), $yVersion, $utf8)
[IO.File]::WriteAllText((Join-Path $dir "$Id.installer.yaml"), $yInstaller, $utf8)
[IO.File]::WriteAllText((Join-Path $dir "$Id.locale.pt-BR.yaml"), $yLocale, $utf8)
Write-Host "Manifesto gerado em: $dir"
Write-Host "SHA-256: $sha"
Write-Host "Valide com:  winget validate --manifest `"$dir`""
