# Divulgação do Sensoryx

Regras de ouro:

- **Leia as regras de cada comunidade antes de postar.** Várias proíbem ou limitam autopromoção (por
  exemplo, exigem que você participe da comunidade antes, ou que o post venha com contexto e não só um link).
- Diga **que você é o autor**. Nunca finja ser um usuário aleatório.
- Não peça estrelas nem votos. Peça **feedback** e **testes** (principalmente em outros processadores, placas de vídeo e periféricos).
- Não use contas extras, trocas de estrelas ou qualquer coisa que simule interesse. O SignPath e as
  comunidades olham interesse **real**.
- Responda os comentários. Um post respondido vale mais que dez sem resposta.

## Repositório (GitHub)

Em **About** (engrenagem na página principal do repositório):

- **Descrição:** `Temperatura, FPS e bateria dos periféricos na barra de tarefas do Windows 11. Leve, em Rust, sem telemetria.`
- **Site:** `https://sensoryx.com.br`
- **Tópicos:** `windows`, `windows-11`, `rust`, `system-monitor`, `taskbar`, `fps`, `hardware-monitor`, `logitech`, `battery`, `overlay`.
- Anexe uma imagem de pré-visualização social em Settings > General > Social preview (use `assets/screenshots/painel-no-jogo.png` ou crie uma 1280x640).

## Texto base (curto)

> **Sensoryx** — um monitor leve para a barra de tarefas do Windows 11: temperatura de CPU e GPU, FPS
> do jogo e bateria do mouse/teclado/headset Logitech, tudo ao lado do relógio. Tem também um painel que
> aparece sobre o jogo com um atalho. Feito em Rust, ~40 MB de memória, sem telemetria, código aberto (MIT).
>
> Sou o autor. O projeto é novo e eu **preciso de testes** em outros PCs e periféricos.
> Download e código: https://github.com/xpedrotx/Sensoryx — site: https://sensoryx.com.br

## Texto para comunidades em português (ex.: grupos de PC gamer, Discord)

> Fiz um programinha gratuito e de código aberto que mostra na barra de tarefas a temperatura da CPU e da
> GPU, o FPS e a bateria do mouse/teclado/headset Logitech (e um painel de FPS que abre sobre o jogo com
> um atalho). Sou o autor e queria **testes em outros PCs e com outros periféricos** para saber o que quebra.
> [captura de tela] Link: https://sensoryx.com.br

## Texto para comunidades em inglês (ex.: r/rust, r/pcmasterrace, r/Logitech)

Adapte ao foco da comunidade; em r/rust fale da parte técnica, em r/pcmasterrace do uso.

> **I made a small open-source taskbar monitor for Windows 11 (Rust, ~40 MB RAM)**
>
> It shows CPU/GPU temperature, FPS and the battery level of Logitech mouse/keyboard/headset next to the
> clock, plus an optional in-game overlay toggled by a hotkey (no injection: it is a transparent window).
> CPU temperature goes through the PawnIO driver; FPS comes from ETW present events; battery from HID++ 2.0.
> No telemetry. MIT licensed. I'm the author. It's a young project, and I especially need testers with other
> CPUs, GPUs and peripherals.
> https://github.com/xpedrotx/Sensoryx

Para r/rust, destaque o que for tecnicamente interessante (renderização por software com SDF numa janela
em camadas, ETW em Rust puro, binário de menos de 1 MB) e prefira o formato "Show & Tell" que a comunidade
costuma usar para projetos próprios.

## Onde procurar e pedir feedback

- Fóruns e comunidades de PC gamer em português (siga as regras de autopromoção de cada um).
- Comunidades de quem usa periféricos Logitech (o diferencial é a bateria sem o G HUB aberto).
- Rust: o fórum `users.rust-lang.org` (categoria de projetos), o r/rust e o "This Week in Rust" (aceita envios
  de projetos novos pelo repositório deles).
- Listas "awesome" de ferramentas de Windows ou de Rust: abra um pull request seguindo o formato da lista.

## Depois de postar

- Marque as issues que chegarem com `bom primeiro teste` para convidar contribuições.
- Atualize o README e o site com o que as pessoas pedirem; isso também é visibilidade.
- Quando o projeto tiver mais estrelas, forks, contribuidores e menções externas, **refaça o pedido ao
  SignPath** e cite os links dessas discussões.
