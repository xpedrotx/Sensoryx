# Code signing policy

## Status

> **Sensoryx releases are not code-signed yet.** Version 0.1.0 and any earlier build are unsigned, so
> Windows SmartScreen may show "unknown publisher". An application to the SignPath Foundation's free
> code signing program for open source projects was **declined on 2026-12-12** because the project does
> not yet show enough public visibility (stars, forks, contributors, external references). The project
> may reapply once it has gained broader recognition.
>
> The text below describes how releases **would** be built and signed if a certificate is obtained
> (from that program or another source). Nothing here claims that signing is currently in place.

Until then, verify any download against the SHA-256 published in the release's `SHA256SUMS.txt`.

## What is signed

Only binaries built from this repository's own source code:

- `sensoryx.exe`
- `SensoryxSetup-<version>.exe` (the installer)

Third-party components are **not** signed by this project. The PawnIO driver is downloaded by the
installer from its author's official release and is signed by its author; the PawnIO modules and the
license texts are copied unmodified (see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).

## How releases are built

Signed releases are built **only** by the GitHub Actions workflow in
[`.github/workflows/release.yml`](.github/workflows/release.yml), on GitHub-hosted runners, from a
version tag (`v*`) on this public repository. The workflow builds from source with a locked dependency
set (`Cargo.lock`), downloads the installer's third-party inputs with pinned SHA-256 hashes
(`installer/fetch-vendor.ps1`) and submits the unsigned artifacts to SignPath. No binary built on a
developer machine is ever signed.

## Team roles

Sensoryx currently has a single maintainer, who holds all three roles:

| Role | Who | Responsibility |
| --- | --- | --- |
| Authors / committers | [@xpedrotx](https://github.com/xpedrotx) | Can change the source code without additional review |
| Reviewers | [@xpedrotx](https://github.com/xpedrotx) | Review changes proposed by anyone else (pull requests) |
| Approvers | [@xpedrotx](https://github.com/xpedrotx) | Approve each signing request |

Multi-factor authentication is required on the GitHub and SignPath accounts used for releases.
Contributions from other people are only merged after the maintainer reviews them.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it.

In practice, the only network accesses are:

- the **installer** downloads the official PawnIO driver installer from GitHub (verified by SHA-256)
  if the driver is not already installed;
- the app's **Updates** tab queries the GitHub Releases API for this repository, only when the user
  clicks "Check now" (or enables the optional check on opening the settings window). No data about the
  user or the computer is sent beyond the request itself.

## System changes

The installer tells the user, before installing, what it will change: it installs the PawnIO kernel driver
if missing (kept on uninstall because other programs may use it), copies the app files, and optionally
creates a scheduled task to start the app at logon. The uninstaller removes the app and the scheduled task.

---

## Política de assinatura de código (resumo em português)

- **Estado:** as versões do Sensoryx **não são assinadas**. O pedido ao programa gratuito do SignPath Foundation
  foi recusado em 12/12/2026 por falta de visibilidade pública do projeto; dá para reaplicar depois. Enquanto
  isso, confira o SHA-256 do `SHA256SUMS.txt` de cada release, ou instale pelo winget.
- **O que seria assinado:** apenas o `sensoryx.exe` e o instalador, compilados a partir deste repositório.
  O driver PawnIO e os módulos são de terceiros e não são assinados por este projeto.
- **Como:** só pelo fluxo `.github/workflows/release.yml`, em servidores do GitHub, a partir de uma tag `v*`.
- **Equipe:** um único mantenedor ([@xpedrotx](https://github.com/xpedrotx)), com autenticação em dois fatores.
- **Privacidade:** o programa não envia informação a outros sistemas, exceto a consulta de atualização que o
  usuário pede, e o download do driver PawnIO feito pelo instalador.
