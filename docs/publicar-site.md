# Publicar o site em sensoryx.com.br

O site é a pasta `site/` (HTML, CSS e um pouco de JavaScript, sem etapa de build). Qualquer hospedagem
estática serve. Duas opções gratuitas, com HTTPS automático:

## Opção 1: Cloudflare Pages (recomendada)

1. Crie uma conta em cloudflare.com (ative a verificação em duas etapas).
2. **Workers & Pages > Create > Pages > Connect to Git** e escolha o repositório `xpedrotx/Sensoryx`.
3. Configure o build: **Framework preset: None**, **Build command:** vazio, **Build output directory:** `site`.
4. Depois do primeiro deploy, abra o projeto > **Custom domains > Set up a domain** e informe
   `sensoryx.com.br` (e `www.sensoryx.com.br`, se quiser).
5. Se o domínio estiver no Registro.br: em registro.br, edite o domínio e troque os servidores DNS pelos
   dois que a Cloudflare indicar (ou crie o registro CNAME que ela pedir, se mantiver o DNS no Registro.br).
   A propagação pode levar de minutos a horas.

O arquivo `site/_headers` já traz cabeçalhos de segurança e cache, e a Cloudflare Pages o lê sozinha.

## Opção 2: GitHub Pages

O GitHub Pages só publica a raiz do repositório ou a pasta `/docs`, não a `site/`. Para usar:

1. Use um fluxo do GitHub Actions que publique a pasta `site/` (**Settings > Pages > Source: GitHub Actions**).
2. Em **Custom domain**, informe `sensoryx.com.br` e marque **Enforce HTTPS**.
3. No DNS do domínio, crie os registros que o GitHub indicar (registros `A` para o domínio raiz).
4. O GitHub Pages **não lê** o `_headers`, então os cabeçalhos de segurança não se aplicam.

## Antes de publicar

- Em `site/config.js`, preencha `pixKey`, `donateUrl` e `donateLabel` (mesmos valores da aba "Apoie o
  criador" em `src/support.rs`). Se ficarem vazios, os cartões de apoio financeiro não aparecem.
- `wingetReady` só vira `true` depois de o pacote ser aprovado no winget.
- O botão de download consulta a API pública do GitHub no navegador do visitante. Se falhar, ele leva à
  página de versões. Por isso só vale a pena apontar o site depois de existir pelo menos um release.
- Cada versão nova do app não exige mexer no site: o botão pega sempre o release mais recente.

## Conferir depois de publicar

- Abra `https://sensoryx.com.br` no celular e no computador.
- Confira o cadeado (HTTPS) e se `/privacidade.html` abre.
- Clique em "Baixar" e veja se o arquivo certo (`SensoryxSetup-x.y.z.exe`) é o oferecido.
