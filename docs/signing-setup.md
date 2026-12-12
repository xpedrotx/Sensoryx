# Configurar a assinatura de código (SignPath)

> **Estado (12/12/2026):** o primeiro pedido ao SignPath Foundation foi **recusado** por falta de visibilidade
> pública (estrelas, forks, contribuidores, referências externas). Este guia continua valendo para uma nova
> tentativa, ou para outro serviço de assinatura, quando o projeto tiver mais reconhecimento.

Este guia é para o dono do projeto e vale **depois** que o SignPath Foundation aprovar o pedido.
Antes disso, o fluxo [`release.yml`](../.github/workflows/release.yml) já funciona, mas gera tudo **sem assinatura**.

## 1. Antes do pedido

1. Ative a autenticação em dois fatores (MFA) na conta do GitHub.
2. Confirme que o repositório é público e que existe um release publicado (já existe: `v0.1.0`).
3. Em <https://signpath.org/terms> use o botão **Apply**. Os requisitos que eles conferem:
   licença aprovada pela OSI sem dupla licença comercial, nenhum componente proprietário, projeto mantido e já lançado,
   a página "Code signing policy" (já existe: [CODE_SIGNING_POLICY.md](../CODE_SIGNING_POLICY.md)) e a política de privacidade.
4. Ao descrever o projeto, diga com clareza que o instalador baixa um driver de kernel assinado de terceiros
   (PawnIO) e que o app lê sensores de hardware. Isso evita surpresa na análise.

## 2. Depois da aprovação, no SignPath

Crie um projeto com estes nomes (o workflow usa exatamente eles; se escolher outros, ajuste o `release.yml`):

| O quê | Nome (slug) |
| --- | --- |
| Projeto | `Sensoryx` |
| Política de assinatura | `release-signing` |
| Configuração de artefato do `.exe` | `exe` |
| Configuração de artefato do instalador | `installer` |

Exemplos de configuração de artefato. **São exemplos: confira o formato na documentação do SignPath**,
porque o esquema pode ter mudado.

`exe` (o GitHub entrega o artefato como `.zip`):

```xml
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <zip-file>
    <pe-file path="sensoryx.exe">
      <authenticode-sign/>
    </pe-file>
  </zip-file>
</artifact-configuration>
```

`installer`:

```xml
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <zip-file>
    <pe-file path="SensoryxSetup-*.exe">
      <authenticode-sign/>
    </pe-file>
  </zip-file>
</artifact-configuration>
```

Vincule o projeto ao repositório `xpedrotx/Sensoryx` pelo conector do GitHub e exija que a assinatura
só aceite builds do workflow `release.yml`, em tags `v*`.

## 3. No GitHub (Settings > Secrets and variables > Actions)

| Tipo | Nome | Valor |
| --- | --- | --- |
| Variável | `SIGNPATH_ORGANIZATION_ID` | o ID da sua organização no SignPath |
| Variável | `SIGNPATH_CONNECTOR_URL` | a URL do conector do GitHub, informada pelo SignPath |
| Segredo | `SIGNPATH_API_TOKEN` | o token de API do SignPath (**nunca** no código) |

Basta existir a variável `SIGNPATH_ORGANIZATION_ID` para o workflow passar a assinar.
Sem ela, ele continua gerando arquivos sem assinatura.

## 4. Publicar uma versão

1. Aumente a versão no `Cargo.toml` (ex.: `0.1.1`) e faça o commit.
2. Crie e envie a tag igual à versão, com o prefixo `v`:

```bash
git tag v0.1.1
```

```bash
git push origin v0.1.1
```

3. Em **Actions > release**, espere o fim e baixe o artefato **`sensoryx-release-files`**
   (o instalador e o `SHA256SUMS.txt`).
4. Crie o release no GitHub com essa tag, anexe os **dois** arquivos e publique (não marque como pré-release,
   senão a aba de atualizações do app não o enxerga).

O workflow confere que a tag bate com a versão do `Cargo.toml`, e, se a assinatura estiver ativa, que a
assinatura é válida; se algo falhar, o build para.

## 5. Testar sem assinatura

Em **Actions > release > Run workflow** (execução manual) o fluxo compila e gera o instalador sem assinar.
Use isso para validar o build antes de pedir a aprovação.

> Este workflow **ainda não foi executado**: foi escrito e revisado, mas a primeira execução real pode mostrar
> ajustes (por exemplo, a versão do Inno Setup instalada pelo Chocolatey no runner).
