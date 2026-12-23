<p align="center">
  <img src="assets/icon.svg" width="112" alt="Logo do Sensoryx">
</p>

<h1 align="center">Sensoryx</h1>

<p align="center">
Temperatura, FPS e bateria dos periféricos na barra de tarefas do Windows 11.<br>
Leve (escrito em Rust), gratuito, de código aberto e sem telemetria.
</p>

<p align="center">
  <a href="https://sensoryx.com.br">Site</a> ·
  <a href="https://github.com/xpedrotx/Sensoryx/releases/latest">Baixar</a> ·
  <a href="https://github.com/xpedrotx/Sensoryx/issues">Relatar um problema</a>
</p>

<p align="center">
  <img src="assets/screenshots/barra-de-tarefas.png" alt="Sensoryx na barra de tarefas" width="620">
</p>

## O que mostra

| Item | Como é lido |
| --- | --- |
| Temperatura da CPU (Intel e AMD Ryzen) | MSR/SMN pelo driver [PawnIO](https://github.com/namazso/PawnIO) |
| Temperatura da GPU NVIDIA | `nvml.dll` do driver gráfico NVIDIA |
| Temperatura da GPU AMD e de outras marcas | o driver de vídeo, pela interface do Windows (D3DKMT); uso e VRAM pelos contadores de desempenho do Windows |
| FPS | eventos ETW de apresentação de quadros (DXGI e D3D9) do processo em primeiro plano; sem jogo, mostra a taxa de atualização da tela (Hz) |
| Bateria Logitech (mouse, teclado, headset) | HID++ 2.0; nos aparelhos que só informam a tensão, como o G733, a porcentagem do G HUB quando ele está aberto |
| Bateria de outras marcas | a que o aparelho informa ao Windows (Bluetooth) ou pelo padrão USB de bateria (HID, página 0x85) |

- **Aparelho desligado** fica vermelho com a última porcentagem lida; **carregando** pulsa em verde.
- Os ícones de CPU e GPU na barra podem ser trocados por palavras, nas configurações.
- **Modo avançado (experimental):** encaixa o widget dentro da barra de tarefas, para o Windows não cobri-lo ao abrir apps. Desligado por padrão, e volta sozinho ao modo normal se o Windows recusar.

## Painel no jogo

Um atalho de teclado (padrão `Ctrl+Shift+F10`) mostra e oculta um painel com FPS, gráfico, uso e temperatura da GPU e da CPU, memória e bateria. Ele é uma janela transparente por cima do jogo: **não injeta nada no processo do jogo**. Funciona em tela cheia sem bordas, não em tela cheia exclusiva.

<p align="center">
  <img src="assets/screenshots/painel-no-jogo.png" alt="Painel no jogo (valores de demonstração)" width="260">
</p>

## Configurações

<p align="center">
  <img src="assets/screenshots/configuracoes-barra.png" alt="Tela de configurações, aba Barra de tarefas" width="640">
</p>

A tela de configurações tem abas para a barra, o painel, as atualizações e o apoio ao projeto. Ela só existe (e só ocupa memória) enquanto está aberta.

## Requisitos

- Windows 11 (64 bits). O app roda como administrador (necessário para o driver e para o ETW).
- Driver PawnIO, que o instalador baixa e instala se não existir.
- Microsoft Edge WebView2 Runtime para a tela de configurações (já vem no Windows 11).

## Instalar

- Baixe o `SensoryxSetup-x.y.z.exe` da [página de versões](https://github.com/xpedrotx/Sensoryx/releases/latest).
- Confira o hash: `(Get-FileHash .\SensoryxSetup-*.exe).Hash` deve ser igual ao do `SHA256SUMS.txt` do release.
- Pelo terminal, quando o pacote estiver aprovado no winget: `winget install Sensoryx`.

## Limitações conhecidas

- **FPS:** jogos que usam só Vulkan ou OpenGL não geram os eventos que o Sensoryx lê.
- **Placas de vídeo:** testadas uma NVIDIA GeForce e uma AMD Radeon RX 9060 XT. Na Radeon, o painel não mostra o consumo (W) nem o clock do núcleo, que o driver não informa por essa via. Placas Intel ainda **não foram testadas**.
- **Processadores:** testados um Intel e um AMD Ryzen 5 5500X3D. Outros modelos devem funcionar, mas não foram verificados.
- **Bateria Logitech:** testados o headset G733 e o mouse PRO X2 SUPERSTRIKE (as porcentagens bateram com o G HUB). Outros modelos devem funcionar, mas não foram verificados. Com o G HUB fechado, a porcentagem do G733 é estimada pela tensão, com menos precisão enquanto ele carrega. O headset G435 não informa a bateria pelo receptor.
- **Bateria de outras marcas:** a leitura por Bluetooth e pelo padrão USB ainda **não foi testada** com um aparelho real. Mouses e headsets com receptor USB próprio costumam usar um protocolo fechado e não aparecem.
- **Anti-cheat:** não foi testado. Alguns anti-cheats bloqueiam drivers de terceiros, como o PawnIO (usado só para a temperatura da CPU).
- **Barra de tarefas:** só a horizontal do monitor principal é tratada.
- **Windows:** o modo avançado foi testado só no Windows 11 build 26200.

## Relatar um problema

Se um sensor não aparecer no seu PC, gere um diagnóstico e anexe-o à [issue](https://github.com/xpedrotx/Sensoryx/issues):

```powershell
& "C:\Program Files\Sensoryx\sensoryx.exe" --diag
```

Ele salva `sensoryx-diagnostico.txt` na Área de Trabalho, com o processador, a placa de vídeo e os aparelhos conectados, sem o nome do PC nem do usuário. Leia o arquivo antes de enviar: o nome de um aparelho Bluetooth pode conter o seu nome.

## Privacidade

Este programa não envia nenhuma informação para outros sistemas em rede, a menos que o usuário peça explicitamente. A porcentagem do G HUB é lida dentro do próprio PC. Os únicos acessos à internet são o do **instalador**, que baixa o instalador oficial do PawnIO (conferindo o SHA-256), e o da aba **Atualizações**, que consulta o GitHub quando você clica em "Verificar agora". Detalhes em [sensoryx.com.br/privacidade.html](https://sensoryx.com.br/privacidade.html).

## Apoie o projeto

O Sensoryx é gratuito e continua gratuito. Se ele é útil para você: dê uma estrela neste repositório, conte para quem usa PC e joga, ou abra uma issue com o modelo do seu periférico. A aba **Apoie o criador** do programa lista as formas de contribuir com um valor.

## Compilar

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1   # requer Inno Setup 6
```

O instalador precisa da pasta `vendor/` (não versionada) com os módulos do PawnIO; veja o cabeçalho de `installer/build-installer.ps1`.

## Código-fonte e atualizações

- Código-fonte e versões: <https://github.com/xpedrotx/Sensoryx>
- A aba **Atualizações** consulta a última versão publicada e só baixa o instalador se o hash SHA-256 (arquivo `SHA256SUMS.txt` do release) conferir.

## Assinatura de código

As versões **não têm assinatura digital**, então o SmartScreen do Windows pode mostrar "editor desconhecido"; confira o SHA-256 de cada release. O pedido de assinatura gratuita ao SignPath Foundation foi **recusado por enquanto** (projeto novo, ainda sem a visibilidade que o programa exige), e pode ser refeito quando o projeto tiver mais uso. Veja a [política de assinatura](CODE_SIGNING_POLICY.md) para como os releases são construídos.

## Licença

[MIT](LICENSE) © 2026 PEDROTX SERVICES. Componentes de terceiros: veja [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
