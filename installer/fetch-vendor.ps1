# Baixa os arquivos do PawnIO usados pelo instalador, para a pasta vendor\ (que nao e versionada).
# Cada arquivo tem o SHA-256 FIXADO aqui: se o conteudo mudar no servidor, o build falha em vez de
# empacotar algo diferente do que foi revisado. Para atualizar uma versao, troque a URL e o hash
# (e revise o que mudou).
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$vendor = Join-Path $root "vendor"

$modulesTag = "0.2.12"   # https://github.com/namazso/PawnIO.Modules (LGPL-2.1-or-later)
$items = @(
  @{ Url = "https://github.com/namazso/PawnIO.Modules/releases/download/$modulesTag/release_0_2_12.zip"
     Sha = "09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d"
     Dest = "pawnio-modules-zip\release_0_2_12.zip" },
  @{ Url = "https://raw.githubusercontent.com/namazso/PawnIO.Modules/$modulesTag/IntelMSR.p"
     Sha = "f5722bb30d83219430feccd92bce92cbc6f0a0e3e04c47d536d7f9246a0a4c64"
     Dest = "pawnio-modules-src\IntelMSR.p" },
  @{ Url = "https://raw.githubusercontent.com/namazso/PawnIO.Modules/$modulesTag/AMDFamily17.p"
     Sha = "8a1808a2e51e184f96d17362991ae900c65a1a23135a68c256ec6759e8297bb9"
     Dest = "pawnio-modules-src\AMDFamily17.p" },
  # Texto da licenca GPL-2.0 do driver (o Sensoryx nao redistribui o driver, so o texto da licenca).
  @{ Url = "https://raw.githubusercontent.com/namazso/PawnIO/master/COPYING"
     Sha = "8177f97513213526df2cf6184d8ff986c675afb514d4e68a404010521b880643"
     Dest = "pawnio-license\COPYING-PawnIO-GPL2.txt" }
)

# Arquivos esperados DEPOIS de extrair o zip dos modulos (conferidos tambem).
$extracted = @{
  "IntelMSR.bin"    = "30a5a302283de1e080dfee99e686eca91d7e53e911095cb91a320fb961f1ce12"
  "AMDFamily17.bin" = "dae74615761b78bdf064dfb3e136252ddcc6fc727d88f14738d0e5800d427a91"
  "COPYING"         = "1e7e6bae5a5bde32f1ae5a7c37a082d1ab03cf89354f7f936ac40be9e39a6531"
}

function Get-Sha([string]$path) { (Get-FileHash $path -Algorithm SHA256).Hash.ToLower() }

foreach ($i in $items) {
  $dest = Join-Path $vendor $i.Dest
  if ((Test-Path $dest) -and ((Get-Sha $dest) -eq $i.Sha)) {
    Write-Host "ok (ja existe)  $($i.Dest)"
    continue
  }
  New-Item -ItemType Directory -Force (Split-Path $dest) | Out-Null
  Write-Host "baixando        $($i.Url)"
  Invoke-WebRequest $i.Url -OutFile $dest -UseBasicParsing
  $got = Get-Sha $dest
  if ($got -ne $i.Sha) {
    Remove-Item $dest -Force
    throw "SHA-256 diferente para $($i.Url)`n  esperado: $($i.Sha)`n  obtido:   $got"
  }
  Write-Host "ok (verificado) $($i.Dest)"
}

$mods = Join-Path $vendor "pawnio-modules"
Expand-Archive -Path (Join-Path $vendor "pawnio-modules-zip\release_0_2_12.zip") -DestinationPath $mods -Force
foreach ($name in $extracted.Keys) {
  $f = Join-Path $mods $name
  if (-not (Test-Path $f)) { throw "Faltou no zip dos modulos: $name" }
  if ((Get-Sha $f) -ne $extracted[$name]) { throw "SHA-256 diferente apos extrair: $name" }
}
Write-Host "Modulos extraidos e verificados em $mods"
