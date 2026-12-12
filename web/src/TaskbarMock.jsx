/* Ilustração em vetor da barra de tarefas do Windows 11 com o Sensoryx.
   Os valores são de demonstração. Tudo é desenhado em SVG: fica nítido em qualquer tela.
   O desenho muda conforme as opções (`cfg`), e é isso que a demonstração interativa usa. */

import { useEffect, useState } from "react";

export const MOCK_DEFAULTS = {
  icons: true,      // ícones no lugar das palavras CPU e GPU
  cpu: true,
  gpu: true,
  fps: true,
  bat: true,        // bateria dos periféricos
  unit: "C",        // "C" ou "F"
  game: false,      // simula um jogo aberto
  mouseOff: false,  // simula o mouse desligado
  charging: true,   // simula o headset carregando
};

const IDLE = { cpu: 46, gpu: 42 };
const GAME = { cpu: 71, gpu: 68 };
const BAT = { headset: 87, mouse: 73, keyboard: 64 };

const ICONS = {
  cpu: (
    <>
      <rect x="7" y="7" width="10" height="10" rx="1.5" />
      <path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3" />
    </>
  ),
  gpu: (
    <>
      <rect x="3" y="6" width="18" height="11" rx="2" />
      <circle cx="9" cy="11.5" r="2.5" />
      <path d="M15 9.5h3M15 13.5h3M6 20h12" />
    </>
  ),
  headset: (
    <>
      <path d="M4 14v-2a8 8 0 0 1 16 0v2" />
      <rect x="3" y="13" width="4" height="6" rx="1.5" />
      <rect x="17" y="13" width="4" height="6" rx="1.5" />
    </>
  ),
  mouse: (
    <>
      <rect x="6" y="3" width="12" height="18" rx="6" />
      <path d="M12 7v4" />
    </>
  ),
  keyboard: (
    <>
      <rect x="2" y="6" width="20" height="12" rx="2" />
      <path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10" />
    </>
  ),
};

const TEXT = "#f4f7ff";
const MUTED = "#9aa6c4";
const RED = "#f87171";
const FONT = "'Segoe UI Variable','Segoe UI',system-ui,-apple-system,sans-serif";
const GAP = 12;
const RIGHT = 362; // borda direita do widget (a bandeja fica logo depois)

/* Ícone de 16 px cujo canto superior esquerdo fica em (x, y). */
function Glyph({ name, x, y, color = "#eaf2ff", className }) {
  return (
    <g className={className} transform={`translate(${x} ${y}) scale(0.667)`} fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      {ICONS[name]}
    </g>
  );
}

const temp = (c, unit) => `${unit === "F" ? Math.round((c * 9) / 5 + 32) : c}°${unit}`;

/* Quais itens aparecem em cada uma das duas linhas, e a largura de cada um. */
function rows(cfg) {
  const top = [];
  const bottom = [];
  if (cfg.cpu) top.push({ k: "cpu", w: cfg.icons ? 78 : 92 });
  if (cfg.gpu) top.push({ k: "gpu", w: cfg.icons ? 78 : 92 });
  if (cfg.fps) bottom.push({ k: "fps", w: 74 });
  if (cfg.bat) bottom.push({ k: "headset", w: 68 }, { k: "mouse", w: 68 }, { k: "keyboard", w: 68 });
  return [top, bottom];
}

const rowWidth = (r) => r.reduce((s, it) => s + it.w, 0) + GAP * Math.max(0, r.length - 1);

function Entry({ it, x, mid, cfg }) {
  const vals = cfg.game ? GAME : IDLE;

  if (it.k === "cpu" || it.k === "gpu") {
    const t = temp(vals[it.k], cfg.unit);
    return cfg.icons ? (
      <g className="mk-item">
        <Glyph name={it.k} x={x} y={mid - 8} />
        <text x={x + 21} y={mid + 5} fill={TEXT} fontSize="14" fontWeight="650">{t}</text>
      </g>
    ) : (
      <g className="mk-item">
        <text x={x} y={mid + 5} fill={MUTED} fontSize="11.5" fontWeight="700">{it.k.toUpperCase()}</text>
        <text x={x + 31} y={mid + 5} fill={TEXT} fontSize="14" fontWeight="650">{t}</text>
      </g>
    );
  }

  if (it.k === "fps") {
    return cfg.game ? (
      <text className="mk-item" x={x} y={mid + 5} fill={TEXT} fontSize="14" fontWeight="650">FPS 98</text>
    ) : (
      <text className="mk-item" x={x} y={mid + 5} fill={TEXT} fontSize="14" fontWeight="650">
        144<tspan dx="3" fill={MUTED} fontSize="11.5" fontWeight="600">Hz</tspan>
      </text>
    );
  }

  // bateria de um periférico
  const off = it.k === "mouse" && cfg.mouseOff;
  const chg = it.k === "headset" && cfg.charging && !off;
  const color = off ? RED : undefined;
  return (
    <g className="mk-item">
      <Glyph name={it.k} x={x} y={mid - 8} color={color} className={chg ? "mk-charge-g" : undefined} />
      <text x={x + 21} y={mid + 5} fill={off ? RED : TEXT} fontSize="14" fontWeight="650" className={chg ? "mk-charge-t" : undefined}>
        {BAT[it.k]}%
      </text>
      {chg && <circle className="mk-dot" cx={x + 16} cy={mid - 6} r="2.6" fill="#34d399" />}
    </g>
  );
}

export default function TaskbarMock({ cfg: given }) {
  const cfg = { ...MOCK_DEFAULTS, ...given };
  // Em telas estreitas a bandeja do sistema sai do desenho, para o widget ficar maior e legível.
  const [narrow, setNarrow] = useState(false);
  useEffect(() => {
    const m = window.matchMedia("(max-width: 640px)");
    const on = () => setNarrow(m.matches);
    on();
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  const W = narrow ? RIGHT + 22 : 554;
  const [top, bottom] = rows(cfg);
  const both = top.length > 0 && bottom.length > 0;
  const none = top.length === 0 && bottom.length === 0;

  const width = none ? 150 : Math.max(rowWidth(top), rowWidth(bottom)) + 28;
  const left = RIGHT - width;
  const boxY = both || none ? 46 : 52;
  const boxH = both || none ? 46 : 34;
  const mids = both ? [59, 78] : [69, 69];

  return (
    <svg className="mock" viewBox={`0 0 ${W} 112`} role="img" fontFamily={FONT}
      aria-label="Ilustração do Sensoryx na barra de tarefas do Windows 11, mostrando temperaturas, FPS e bateria dos periféricos">
      <defs>
        <linearGradient id="mk-wall" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#1b1450" />
          <stop offset="0.55" stopColor="#10264a" />
          <stop offset="1" stopColor="#2c1253" />
        </linearGradient>
        <radialGradient id="mk-glow1" cx="0.2" cy="0.1" r="0.6">
          <stop offset="0" stopColor="#22d3ee" stopOpacity="0.34" />
          <stop offset="1" stopColor="#22d3ee" stopOpacity="0" />
        </radialGradient>
        <radialGradient id="mk-glow2" cx="0.85" cy="0.05" r="0.55">
          <stop offset="0" stopColor="#d946ef" stopOpacity="0.32" />
          <stop offset="1" stopColor="#d946ef" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="mk-bar" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#222638" stopOpacity="0.92" />
          <stop offset="1" stopColor="#12141f" stopOpacity="0.96" />
        </linearGradient>
        <linearGradient id="mk-ring" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#22d3ee" />
          <stop offset="1" stopColor="#d946ef" />
        </linearGradient>
        <filter id="mk-shadow" x="-10%" y="-30%" width="120%" height="180%">
          <feDropShadow dx="0" dy="6" stdDeviation="7" floodColor="#000" floodOpacity="0.45" />
        </filter>
      </defs>

      {/* papel de parede */}
      <rect width={W} height="112" rx="20" fill="url(#mk-wall)" />
      <rect width={W} height="112" rx="20" fill="url(#mk-glow1)" />
      <rect width={W} height="112" rx="20" fill="url(#mk-glow2)" />

      {/* barra de tarefas */}
      <rect x="10" y="40" width={W - 20} height="58" rx="14" fill="url(#mk-bar)" filter="url(#mk-shadow)" />
      <rect x="10.5" y="40.5" width={W - 21} height="57" rx="13.5" fill="none" stroke="#ffffff" strokeOpacity="0.1" />

      {/* widget do Sensoryx */}
      <rect x={left} y={boxY} width={width} height={boxH} rx="11" fill="#ffffff" fillOpacity="0.045" />
      <rect x={left + 0.5} y={boxY + 0.5} width={width - 1} height={boxH - 1} rx="10.5" fill="none" stroke="url(#mk-ring)" strokeOpacity="0.55" />

      {none && (
        <text x={left + width / 2} y="73" textAnchor="middle" fill={MUTED} fontSize="12.5">Nada selecionado</text>
      )}
      {[top, bottom].map((r, ri) => {
        if (r.length === 0) return null;
        const mid = both ? mids[ri] : mids[0];
        let x = left + 14;
        return r.map((it) => {
          const el = <Entry key={`${it.k}-${cfg.icons}-${cfg.game}`} it={it} x={x} mid={mid} cfg={cfg} />;
          x += it.w + GAP;
          return el;
        });
      })}

      {/* bandeja do sistema */}
      {!narrow && (<g transform="translate(94 0)">
        <path d="M282 62l5 5 5-5" fill="none" stroke="#cfd6ea" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" transform="translate(0 4)" />
        <g fill="none" stroke="#cfd6ea" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
          <rect x="304" y="60" width="14" height="10" rx="1.5" />
          <path d="M308 73h6M311 70v3" />
          <path d="M328 64.5v5h3l4 3.5v-12l-4 3.5z" />
          <path d="M339 64.5a4 4 0 0 1 0 5" />
        </g>
        <text x="378" y="64" textAnchor="middle" fill="#e6ebf8" fontSize="11.5" fontWeight="500">09:08</text>
        <text x="378" y="79" textAnchor="middle" fill="#e6ebf8" fontSize="11" fontWeight="400">12/12/2026</text>
        <g fill="none" stroke="#cfd6ea" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
          <path d="M430 60.5a5 5 0 0 0-5 5v3l-1.5 2.5h13l-1.5-2.5v-3a5 5 0 0 0-5-5z" />
          <path d="M428 74a2 2 0 0 0 4 0" />
        </g>
      </g>)}
    </svg>
  );
}
