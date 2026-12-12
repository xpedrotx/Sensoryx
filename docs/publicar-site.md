# Publicar o site em sensoryx.com.br

O site é um projeto React (Vite) na pasta `web/`. O `npm run build` gera a pasta `web/dist` com o HTML da página
já pré-renderizado (rápido e bom para buscadores) e o React "liga" a interatividade no navegador.

## Ver o site no seu computador

```bash
cd web
npm install        # só na primeira vez
npm run dev        # desenvolvimento, em http://localhost:5173
```

Para ver exatamente o que será publicado:

```bash
npm run build
npm run preview    # http://localhost:4173
```

## Onde mudar o conteúdo

- Textos e seções: `web/src/App.jsx`.
- Pix, Ko-fi e o aviso do winget: `web/src/config.js` (mesmos valores de `src/support.rs`). O que ficar vazio não aparece.
- Cores e layout: `web/src/styles.css`.
- Imagens: `web/public/img/`. A página de privacidade é `web/public/privacidade.html`.

## Opção 1: Cloudflare Pages (recomendada)

1. Crie uma conta em cloudflare.com (ative a verificação em duas etapas).
2. **Workers & Pages > Create > Pages > Connect to Git** e escolha o repositório `xpedrotx/Sensoryx`.
3. Configure o build:
   - **Framework preset:** None (ou React/Vite, se oferecido)
   - **Root directory:** `web`
   - **Build command:** `npm run build`
   - **Build output directory:** `dist`
   - **Variável de ambiente:** `NODE_VERSION` = `22`
4. Depois do primeiro deploy, abra o projeto > **Custom domains > Set up a domain** e informe `sensoryx.com.br` (e `www.sensoryx.com.br`, se quiser).
5. Se o domínio estiver no Registro.br: em registro.br, troque os servidores DNS pelos dois que a Cloudflare indicar (ou crie o CNAME que ela pedir, se mantiver o DNS no Registro.br). A propagação pode levar de minutos a horas.

O arquivo `web/public/_headers` traz cabeçalhos de segurança e cache, e a Cloudflare Pages o lê sozinha. Cada `git push` na `main` publica uma versão nova.

## Opção 2: GitHub Pages

1. Use um fluxo do GitHub Actions que rode `npm ci && npm run build` dentro de `web/` e publique `web/dist` (**Settings > Pages > Source: GitHub Actions**).
2. Em **Custom domain**, informe `sensoryx.com.br` e marque **Enforce HTTPS**.
3. No DNS do domínio, crie os registros que o GitHub indicar (registros `A` para o domínio raiz).
4. O GitHub Pages **não lê** o `_headers`, então os cabeçalhos de segurança não se aplicam.

## Antes de publicar

- O botão de download consulta a API pública do GitHub no navegador do visitante. Se falhar, ele leva à página de versões. Só vale apontar o site depois de existir o release com as mudanças que você quer mostrar.
- `wingetReady` em `web/src/config.js` só vira `true` depois de o pacote ser aprovado no winget.
- Cada versão nova do app não exige mexer no site: o botão pega sempre o release mais recente.

## Conferir depois de publicar

- Abra `https://sensoryx.com.br` no celular e no computador.
- Confira o cadeado (HTTPS) e se `/privacidade.html` abre.
- Clique em "Baixar" e veja se o arquivo certo (`SensoryxSetup-x.y.z.exe`) é o oferecido.
