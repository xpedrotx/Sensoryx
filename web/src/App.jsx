import { useEffect, useState } from "react";
import { SITE } from "./config.js";
import TaskbarMock from "./TaskbarMock.jsx";
import Demo from "./Demo.jsx";

const REPO_URL = `https://github.com/${SITE.repo}`;

/* ---------- pequenos blocos ---------- */

function Icon({ children }) {
  return (
    <div className="ic">
      <svg viewBox="0 0 24 24" aria-hidden="true">{children}</svg>
    </div>
  );
}

function Card({ icon, title, children }) {
  return (
    <div className="card">
      {icon && <Icon>{icon}</Icon>}
      <h3>{title}</h3>
      <p>{children}</p>
    </div>
  );
}

function Section({ id, alt, title, sub, children, narrow }) {
  return (
    <section id={id} className={alt ? "alt" : undefined}>
      <div className="wrap" style={narrow ? { maxWidth: 820 } : undefined}>
        {title && <h2>{title}</h2>}
        {sub && <p className="sub">{sub}</p>}
        {children}
      </div>
    </section>
  );
}

/* ---------- último release do GitHub ---------- */

function useLatestRelease() {
  const [rel, setRel] = useState(null);
  useEffect(() => {
    let alive = true;
    fetch(`https://api.github.com/repos/${SITE.repo}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
      .then((r) => (r.ok ? r.json() : Promise.reject()))
      .then((j) => {
        const asset = (j.assets || []).find((a) => /^SensoryxSetup-.*\.exe$/.test(a.name));
        if (!alive || !asset) return;
        setRel({
          version: String(j.tag_name || "").replace(/^v/, ""),
          url: asset.browser_download_url,
          name: asset.name,
          mb: (asset.size / 1048576).toFixed(1).replace(".", ","),
          date: new Date(j.published_at).toLocaleDateString("pt-BR"),
          sha: /^sha256:/.test(asset.digest || "") ? asset.digest.slice(7) : null,
        });
      })
      .catch(() => {}); // mantém os links para a página de versões
    return () => { alive = false; };
  }, []);
  return rel;
}

/* ---------- seções ---------- */

function Header() {
  return (
    <header className="top">
      <div className="wrap">
        <a className="brand" href="#">
          <img src="/favicon.svg" alt="" width="30" height="30" />Sensoryx
        </a>
        <nav className="links">
          <a href="#recursos" className="hide-m">Recursos</a>
          <a href="#experimente" className="hide-m">Experimente</a>
          <a href="#como-funciona" className="hide-m">Sobre</a>
          <a href="#faq" className="hide-m">Perguntas</a>
          <a href={REPO_URL}>GitHub</a>
          <a className="btn" href="#baixar" style={{ padding: "8px 16px", fontSize: 15 }}>Baixar</a>
        </nav>
      </div>
    </header>
  );
}

function Hero({ rel }) {
  const dl = rel ? rel.url : `${REPO_URL}/releases/latest`;
  return (
    <section className="hero">
      <div className="wrap">
        <img className="logo" src="/favicon.svg" alt="Logo do Sensoryx" width="96" height="96" />
        <h1>Temperatura, FPS e bateria<br /><span className="g">na sua barra de tarefas</span></h1>
        <p className="lead">
          Veja o que está acontecendo no seu PC sem sair do jogo: a temperatura do processador e da placa de vídeo, o FPS e a
          carga da bateria do mouse, do teclado e do headset. Leve, gratuito e sem coletar nenhum dado seu.
        </p>
        <div className="cta">
          <a className="btn" href={dl}>Baixar para Windows</a>
          <a className="btn ghost" href="#recursos">Conhecer os recursos</a>
        </div>
        <p className="meta">
          {rel ? `Versão ${rel.version} · ` : ""}Windows 11 (64 bits) · 100% gratuito
        </p>
        <div className="shot-bar">
          <TaskbarMock />
          <p className="shot-cap">Ilustração com valores de demonstração.</p>
        </div>
      </div>
    </section>
  );
}

const FEATURES = [
  { title: "Temperatura do processador", text: "Acompanhe o calor da CPU em tempo real, em processadores Intel e AMD Ryzen.",
    icon: (<><rect x="7" y="7" width="10" height="10" rx="1.5" /><path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3" /></>) },
  { title: "Temperatura da placa de vídeo", text: "Veja o calor da sua placa de vídeo enquanto joga. Funciona com NVIDIA GeForce e AMD Radeon.",
    icon: (<><rect x="3" y="6" width="18" height="11" rx="2" /><circle cx="9" cy="11.5" r="2.5" /><path d="M15 9.5h3M15 13.5h3M6 20h12" /></>) },
  { title: "FPS dos jogos", text: "Saiba quantos quadros por segundo o seu jogo está rodando. Fora dos jogos, ele mostra a taxa de atualização do monitor, por exemplo 144 Hz.",
    icon: (<><path d="M4 18a8 8 0 1 1 16 0" /><path d="M12 18l4-6" /></>) },
  { title: "Bateria dos periféricos", text: "Acompanhe a carga do mouse, do teclado e do headset sem fio da Logitech. Se um aparelho desliga, ele fica vermelho com a última carga lida. Enquanto carrega, o ícone pulsa.",
    icon: (<><rect x="3" y="8" width="16" height="9" rx="2" /><path d="M21 11v3M6 11v3" /></>) },
  { title: "Painel dentro do jogo", text: "Um cartão com todas as informações que você mostra e esconde com um atalho do teclado, por cima do jogo.",
    icon: (<><rect x="3" y="4" width="18" height="14" rx="2" /><path d="M7 9h4M7 13h7" /></>) },
  { title: "Sem coletar dados", text: "Nenhuma informação sua sai do computador. Ele não tem anúncios, cadastro nem conta.",
    icon: (<><path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6l8-3z" /><path d="M9 12l2 2 4-4" /></>) },
];

function Features() {
  return (
    <Section id="recursos" alt title="Tudo o que importa, sem ocupar espaço"
      sub="O Sensoryx fica ao lado do relógio, em duas linhas pequenas. Não abre janelas e quase não pesa no seu computador.">
      <div className="grid g3">
        {FEATURES.map((f) => <Card key={f.title} icon={f.icon} title={f.title}>{f.text}</Card>)}
      </div>
    </Section>
  );
}

function PanelSection() {
  return (
    <section id="painel">
      <div className="wrap split">
        <div>
          <h2>Um painel que aparece quando você quer</h2>
          <p className="sub" style={{ marginBottom: 10 }}>
            Aperte o atalho (o padrão é <code>Ctrl+Shift+F10</code>) e o painel aparece sobre o jogo, com o FPS, um gráfico, o uso
            e a temperatura da placa de vídeo e do processador, a memória e a bateria dos periféricos. Aperte de novo para esconder.
          </p>
          <ul className="list">
            <li><b>Seguro para jogar:</b> o painel é só uma janelinha transparente por cima do jogo. Ele não mexe nos arquivos nem no funcionamento do jogo.</li>
            <li>Escolha o <b>canto da tela</b>, o <b>tamanho</b> e a <b>transparência</b>.</li>
            <li>Aparece nos jogos em <b>janela sem bordas</b>, que é o modo padrão da maioria dos jogos de hoje. Não aparece em tela cheia exclusiva.</li>
          </ul>
          <p style={{ fontSize: 13, color: "var(--muted)", marginTop: 14 }}>Imagem com valores de demonstração.</p>
        </div>
        <div className="frame" style={{ maxWidth: 310, margin: "0 auto" }}>
          <img src="/img/painel-no-jogo.png" width="308" height="606" loading="lazy"
            alt="Painel do Sensoryx com FPS, placa de vídeo, processador e periféricos" />
        </div>
      </div>
    </section>
  );
}

const TABS = [
  { id: "painel", label: "Painel no jogo", img: "/img/configuracoes-painel.png", h: 1290 },
  { id: "atualizacoes", label: "Atualizações", img: "/img/configuracoes-atualizacoes.png", h: 705 },
  { id: "apoio", label: "Apoie o criador", img: "/img/configuracoes-apoio.png", h: 1290 },
];

function ConfigTabs() {
  const [tab, setTab] = useState(TABS[0]);
  return (
    <Section id="config" alt title="Do seu jeito, em português"
      sub="Além da barra, você escolhe o atalho do teclado, a aparência do painel no jogo e confere se há versão nova.">
      <div className="tabs" role="tablist">
        {TABS.map((t) => (
          <button key={t.id} role="tab" aria-selected={tab.id === t.id} className={tab.id === t.id ? "on" : undefined}
            onClick={() => setTab(t)}>{t.label}</button>
        ))}
      </div>
      <div className="frame">
        <img src={tab.img} width="1470" height={tab.h} loading="lazy" alt={`Tela de configurações do Sensoryx: ${tab.label}`} />
      </div>
    </Section>
  );
}

function HowItWorks() {
  return (
    <Section id="como-funciona" title="Feito para não atrapalhar" sub="Ele só consulta o que precisa, na hora em que precisa.">
      <div className="grid">
        <Card title="Leve de verdade">O programa usa cerca de 40 MB de memória e quase nenhum processamento. O instalador tem menos de 3 MB. A tela de configurações só abre quando você pede.</Card>
        <Card title="Não mexe nos seus jogos">Ele não entra nos jogos nem altera nenhum programa. Só lê informações que o próprio Windows já fornece.</Card>
        <Card title="Um componente para ler a temperatura">Para medir a temperatura do processador, o Sensoryx instala um pequeno componente do sistema (driver) chamado <a href="https://github.com/namazso/PawnIO">PawnIO</a>, gratuito e de código aberto. O instalador baixa o componente do site oficial e confere se o arquivo está íntegro.</Card>
        <Card title="Aberto e transparente">O Sensoryx é gratuito, e todo o código está aberto no <a href={REPO_URL}>GitHub</a> para qualquer pessoa conferir.</Card>
      </div>
    </Section>
  );
}

function Download({ rel }) {
  const url = rel ? rel.url : `${REPO_URL}/releases/latest`;
  return (
    <Section id="baixar" alt title="Baixar o Sensoryx" sub="Instalador para Windows 11 de 64 bits. Gratuito.">
      <div className="dl">
        <div className="card">
          <h3>Instalador <span className="k">{rel ? `versão ${rel.version}` : "última versão"}</span></h3>
          <p style={{ margin: "6px 0 16px" }}>
            {rel ? `${rel.name} · ${rel.mb} MB · publicado em ${rel.date}` : "O botão leva ao instalador da versão mais recente."}
          </p>
          <a className="btn" href={url}>Baixar o Sensoryx</a>
          <p style={{ marginTop: 16, fontSize: 13 }}>
            Código de verificação do arquivo (SHA-256): <code style={{ wordBreak: "break-all" }}>{rel?.sha || "veja o arquivo SHA256SUMS.txt na página da versão"}</code>
          </p>
          {SITE.wingetReady && (
            <div><p style={{ margin: "16px 0 0", fontSize: 14 }}>Ou, pelo Terminal do Windows:</p><pre>winget install Sensoryx</pre></div>
          )}
        </div>
        <div>
          <div className="warn">
            <b>Sobre o aviso do Windows.</b> O instalador ainda <b>não tem assinatura digital</b>, então o Windows pode mostrar a
            tela azul "O Windows protegeu o computador". Isso acontece com qualquer programa novo e sem assinatura. Para continuar,
            clique em <b>Mais informações</b> e depois em <b>Executar assim mesmo</b>.
            <details style={{ marginTop: 10 }}>
              <summary>Como ter certeza de que o arquivo é o original (opcional)</summary>
              <p>Abra o PowerShell na pasta do download e rode o comando abaixo. O resultado deve ser igual ao código de verificação mostrado ao lado.</p>
              <pre>(Get-FileHash .\SensoryxSetup-*.exe).Hash</pre>
            </details>
          </div>
          <p style={{ fontSize: 14, color: "var(--muted)", marginTop: 14 }}>
            <b style={{ color: "var(--text)" }}>Requisitos:</b> Windows 11 de 64 bits. Ao abrir, o programa pede permissão de
            administrador, que o Windows exige para ler a temperatura do processador e o FPS.
          </p>
        </div>
      </div>
    </Section>
  );
}

const FAQ = [
  ["Ele deixa o PC ou os jogos mais lentos?", "Ele usa pouca memória (cerca de 40 MB) e quase nenhum processamento. Ainda não medimos o efeito dele em cada jogo, então, se notar qualquer diferença, conte para nós no GitHub."],
  ["Funciona com placa de vídeo AMD ou Intel?", "Com AMD, sim: testamos em uma Radeon RX 9060 XT, e a temperatura e o FPS apareceram certos. Em placas Intel ainda não testamos, então a temperatura pode não aparecer. O restante (processador, FPS e bateria) não depende da marca da placa. O painel no jogo mostra alguns detalhes a mais em placas NVIDIA, como o consumo de energia."],
  ["E com processador AMD Ryzen?", "Sim. Testamos em um Ryzen 5 5500X3D, e a temperatura apareceu certa. Outros modelos devem funcionar do mesmo jeito. Se no seu não funcionar, conte para nós no GitHub."],
  ["Quais periféricos mostram a bateria?", "Mouses, teclados e headsets sem fio da Logitech. Testamos o headset G733 e o mouse PRO X2 SUPERSTRIKE. Outros modelos Logitech devem funcionar, mas ainda não foram conferidos, e o headset G435 não informa a carga ao computador. De outras marcas, o Sensoryx tenta mostrar os aparelhos Bluetooth que informam a carga ao Windows, mas essa parte é nova e ainda não foi testada. Mouses e headsets de outras marcas que usam o próprio receptor USB ainda não são compatíveis."],
  ["Preciso deixar o Logitech G HUB aberto?", "Não. O Sensoryx lê os aparelhos direto. A diferença aparece em alguns headsets, como o G733, que não informam a porcentagem exata da bateria: com o G HUB aberto, o Sensoryx mostra o mesmo número que ele. Com o G HUB fechado, mostra uma estimativa."],
  ["O FPS funciona em qualquer jogo?", "Funciona na grande maioria dos jogos para Windows (os que usam DirectX 9, 10, 11 ou 12). Alguns jogos que usam apenas Vulkan ou OpenGL ainda não aparecem."],
  ["Posso ser banido por usar em jogos online?", "O Sensoryx não mexe nos jogos nem coloca nada dentro deles. Mesmo assim, ainda não o testamos com programas anti-cheat, e alguns bloqueiam componentes de sistema de terceiros, como o PawnIO, que lê a temperatura do processador. Se você joga online com anti-cheat rígido, confira as regras do jogo ou deixe o Sensoryx fechado durante a partida."],
  ["Por que ele pede permissão de administrador?", "Para ler a temperatura do processador e o FPS, o Windows exige essa permissão. Se você marcar \"Iniciar com o Windows\", ele abre sozinho quando o PC liga, sem pedir de novo."],
  ["O que ele envia pela internet?", "Nada. O único acesso à internet é a verificação de atualização, e só quando você clica em \"Verificar agora\"."],
  ["Por que o instalador não tem assinatura digital?", "A assinatura exige um certificado pago ou a aprovação de um programa para projetos gratuitos. O nosso pedido foi recusado por enquanto, porque o projeto ainda é novo e pouco conhecido. Até lá, você pode conferir o código de verificação de cada versão."],
  ["Como desinstalo?", "Em Configurações do Windows, abra Aplicativos instalados e remova o Sensoryx. O programa e o início automático são apagados. O componente PawnIO continua no PC, porque outros programas podem usá-lo."],
];

function Faq() {
  return (
    <section id="faq">
      <div className="wrap" style={{ maxWidth: 820 }}>
        <h2>Perguntas frequentes</h2>
        {FAQ.map(([q, a]) => (
          <details key={q}>
            <summary>{q}</summary>
            <p>{a}{q.startsWith("O que ele envia") && <> <a href="/privacidade.html">Ver a política de privacidade</a>.</>}</p>
          </details>
        ))}
      </div>
    </section>
  );
}

function Support() {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    if (navigator.clipboard?.writeText) navigator.clipboard.writeText(SITE.pixKey).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1800); });
  };
  const donate = SITE.donateUrl.startsWith("https://");
  return (
    <section id="apoie" className="alt support">
      <div className="wrap" style={{ maxWidth: 820 }}>
        <h2>Apoie o criador</h2>
        <p className="sub" style={{ margin: "0 auto" }}>
          O Sensoryx é gratuito e não tem anúncios. Se ele é útil para você, estas são formas de ajudar. Nada é obrigatório.
        </p>
        <div className="grid">
          <Card title="Dar uma estrela">A forma mais simples e gratuita: uma estrela na <a href={REPO_URL}>página do projeto no GitHub</a>.</Card>
          <Card title="Contar para alguém">Indicar para um amigo ou numa comunidade de PC e jogos ajuda outras pessoas a encontrarem o programa.</Card>
          <Card title="Contar o seu caso">Diga, <a href={`${REPO_URL}/issues/new`}>aqui no GitHub</a>, qual é o modelo do seu mouse, teclado ou headset e se funcionou.</Card>
          {donate && (
            <div className="card">
              <h3>{SITE.donateLabel || "Contribuir"}</h3>
              <p>Contribuição única ou mensal, no valor que você quiser.</p>
              <p style={{ marginTop: 12 }}><a className="btn" href={SITE.donateUrl}>Abrir página</a></p>
            </div>
          )}
          {SITE.pixKey && (
            <div className="card">
              <h3>Pix</h3>
              <p>{[SITE.pixName && `Recebedor: ${SITE.pixName}`, SITE.pixBank && `Banco: ${SITE.pixBank}`].filter(Boolean).join(" · ")}</p>
              <p style={{ marginTop: 10 }}><code style={{ wordBreak: "break-all" }}>{SITE.pixKey}</code></p>
              <p style={{ marginTop: 12 }}><button className="btn ghost" type="button" onClick={copy}>{copied ? "Copiado!" : "Copiar chave"}</button></p>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}

function Footer() {
  return (
    <footer>
      <div className="wrap">
        <div>© 2026 Sensoryx · Programa gratuito e de código aberto (licença MIT)</div>
        <div style={{ display: "flex", gap: 18, flexWrap: "wrap" }}>
          <a href="/privacidade.html">Privacidade</a>
          <a href={REPO_URL}>Código-fonte</a>
          <a href={`${REPO_URL}/releases`}>Todas as versões</a>
          <a href={`${REPO_URL}/blob/main/THIRD_PARTY_NOTICES.md`}>Créditos e licenças de terceiros</a>
        </div>
      </div>
    </footer>
  );
}

export default function App() {
  const rel = useLatestRelease();
  return (
    <>
      <Header />
      <main>
        <Hero rel={rel} />
        <Features />
        <Demo />
        <PanelSection />
        <ConfigTabs />
        <HowItWorks />
        <Download rel={rel} />
        <Faq />
        <Support />
      </main>
      <Footer />
    </>
  );
}
