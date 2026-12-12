# Publicar o Sensoryx no winget

O winget instala programas pelo terminal (`winget install Sensoryx`). Os pacotes ficam no repositório
público [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs), e quem abre o pedido é
**você**, com a sua conta do GitHub.

## O que o script faz

`make-manifest.ps1` lê o release **já publicado** no GitHub e gera os 3 arquivos YAML. O SHA-256 vem do
próprio GitHub (o mesmo hash que o app confere na aba Atualizações), então o manifesto sempre descreve
exatamente o arquivo que as pessoas baixam. O manifesto de 0.1.0 foi gerado e passou em
`winget validate`.

```powershell
powershell -ExecutionPolicy Bypass -File winget\make-manifest.ps1 -Version 0.1.0
```

A saída fica em `winget\manifests\p\PEDROTXSERVICES\Sensoryx\0.1.0\`.

## Passo a passo (só você pode fazer)

1. No GitHub, faça um **fork** de `microsoft/winget-pkgs`.
2. Clone o seu fork e crie uma branch (por exemplo `sensoryx-0.1.0`).
3. Copie a pasta `PEDROTXSERVICES` gerada para `manifests\p\` dentro do fork, mantendo a estrutura
   `manifests\p\PEDROTXSERVICES\Sensoryx\0.1.0\`.
4. Valide: `winget validate --manifest manifests\p\PEDROTXSERVICES\Sensoryx\0.1.0`.
5. Teste a instalação local (precisa ativar uma vez, em PowerShell de administrador):
   `winget settings --enable LocalManifestFiles`, depois
   `winget install --manifest manifests\p\PEDROTXSERVICES\Sensoryx\0.1.0`.
6. Faça o commit, o push e abra o **pull request** para `microsoft/winget-pkgs`. O robô de validação
   comenta o resultado no próprio pull request.
7. Quando for aprovado, mude `wingetReady: true` em `web\src\config.js` para o site mostrar o comando.

## Pontos de atenção

- O robô instala o programa numa máquina de teste e roda antivírus. Como o instalador **não é assinado**
  e instala um driver, pode haver pedido de ajustes; leia os comentários do pull request.
- O instalador precisa de internet (baixa o PawnIO). Se o validador reclamar disso, diga no pull
  request que o download é do GitHub oficial e conferido por hash.
- A cada versão nova, rode o script com `-Version` e abra outro pull request (ou use a ferramenta
  oficial `wingetcreate update`).
- Eu não abro o pull request por você: ele publica algo em nome da sua conta.
