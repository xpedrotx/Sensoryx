import { useState } from "react";
import TaskbarMock, { MOCK_DEFAULTS } from "./TaskbarMock.jsx";

/* Demonstração interativa: as mesmas opções da tela de configurações do programa,
   mexendo numa ilustração da barra de tarefas. Nada aqui lê o seu computador. */

const START = { ...MOCK_DEFAULTS, charging: false };

const OPTIONS = [
  { key: "icons", title: "Ícones de CPU e GPU", desc: "Troca as palavras \"CPU\" e \"GPU\" por ícones, deixando a barra mais limpa." },
  { key: "cpu", title: "Temperatura da CPU", desc: "A temperatura do processador." },
  { key: "gpu", title: "Temperatura da GPU", desc: "A temperatura da placa de vídeo." },
  { key: "fps", title: "FPS", desc: "O FPS do jogo. Fora dos jogos, a taxa de atualização do monitor." },
  { key: "bat", title: "Bateria dos periféricos", desc: "Mouse, teclado e headset compatíveis." },
];

const SIM = [
  { key: "game", title: "Abrir um jogo", desc: "Mostra o FPS do jogo e temperaturas mais altas." },
  { key: "mouseOff", title: "Desligar o mouse", desc: "O ícone fica vermelho e mantém a última carga lida." },
  { key: "charging", title: "Colocar o headset para carregar", desc: "O ícone pulsa enquanto carrega." },
];

function Switch({ on, onChange, label }) {
  return (
    <button type="button" role="switch" aria-checked={on} aria-label={label} className="sw" onClick={() => onChange(!on)}>
      <i />
    </button>
  );
}

function Row({ title, desc, children }) {
  return (
    <div className="opt">
      <div>
        <div className="opt-t">{title}</div>
        {desc && <div className="opt-d">{desc}</div>}
      </div>
      {children}
    </div>
  );
}

export default function Demo() {
  const [cfg, setCfg] = useState(START);
  const set = (key) => (value) => setCfg((c) => ({ ...c, [key]: value }));
  const changed = JSON.stringify(cfg) !== JSON.stringify(START);

  return (
    <section id="experimente">
      <div className="wrap">
        <h2>Experimente: monte a sua barra</h2>
        <p className="sub">
          Estas são as mesmas opções do programa. Ligue e desligue e veja como a barra de tarefas fica. É só uma demonstração,
          com valores de exemplo.
        </p>

        <div className="demo-prev">
          <TaskbarMock cfg={cfg} />
        </div>

        <div className="demo-grid">
          <div className="opts">
            {OPTIONS.map((o) => (
              <Row key={o.key} title={o.title} desc={o.desc}>
                <Switch on={cfg[o.key]} onChange={set(o.key)} label={o.title} />
              </Row>
            ))}
            <Row title="Unidade da temperatura" desc="Graus Celsius ou Fahrenheit.">
              <div className="seg" role="group" aria-label="Unidade da temperatura">
                {["C", "F"].map((u) => (
                  <button key={u} type="button" aria-pressed={cfg.unit === u} className={cfg.unit === u ? "on" : undefined} onClick={() => set("unit")(u)}>
                    °{u}
                  </button>
                ))}
              </div>
            </Row>
          </div>

          <div className="opts">
            <div className="opts-h">Para testar os avisos</div>
            {SIM.map((o) => (
              <Row key={o.key} title={o.title} desc={o.desc}>
                <Switch on={cfg[o.key]} onChange={set(o.key)} label={o.title} />
              </Row>
            ))}
            <p className="demo-note">Estas três opções existem só aqui, para você ver como os avisos aparecem. No programa, eles acontecem sozinhos.</p>
            <button type="button" className="btn ghost demo-reset" disabled={!changed} onClick={() => setCfg(START)}>
              Voltar ao padrão
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}
