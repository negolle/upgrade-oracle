// Mini tutorial: how to export a build code from Path of Building (PoE2).
// The pictures are simplified drawings of PoB's screen, not screenshots; the button
// names match PoB 0.23 ("Import/Export Build", "Build Sharing", "Generate", "Copy").

const C = {
  bg: "#0d0c0b",
  panel: "#1a1815",
  line: "#3a342c",
  text: "#b5ad9f",
  dim: "#6d675d",
  hi: "#d9b36c",
};

function Frame({ children }: { children: React.ReactNode }) {
  return (
    <svg viewBox="0 0 320 180" className="tut-img" role="img">
      <rect x="0.5" y="0.5" width="319" height="179" rx="6" fill={C.bg} stroke={C.line} />
      <rect x="0.5" y="0.5" width="319" height="18" rx="6" fill={C.panel} stroke={C.line} />
      <circle cx="12" cy="10" r="3" fill={C.dim} />
      <circle cx="22" cy="10" r="3" fill={C.dim} />
      <text x="36" y="13" fontSize="8" fill={C.dim}>Path of Building (PoE2)</text>
      {children}
    </svg>
  );
}

function Sidebar({ highlight }: { highlight?: boolean }) {
  return (
    <g>
      <rect x="8" y="26" width="86" height="146" rx="3" fill={C.panel} stroke={C.line} />
      <rect x="14" y="32" width="74" height="16" rx="2" fill={highlight ? "#3a2f17" : C.bg}
        stroke={highlight ? C.hi : C.line} strokeWidth={highlight ? 2 : 1} />
      <text x="51" y="43" fontSize="7.5" textAnchor="middle" fill={highlight ? C.hi : C.text}>
        Import/Export Build
      </text>
      {[0, 1, 2].map((i) => (
        <rect key={i} x="14" y={56 + i * 14} width="74" height="9" rx="2" fill={C.bg} stroke={C.line} />
      ))}
    </g>
  );
}

function Sharing({ step }: { step: 2 | 3 }) {
  return (
    <g>
      <rect x="102" y="26" width="210" height="146" rx="3" fill={C.panel} stroke={C.line} />
      <text x="110" y="40" fontSize="8" fill={C.text}>Build Sharing</text>
      <text x="110" y="56" fontSize="6.5" fill={C.dim}>Generate a code to share this build…</text>
      <rect x="250" y="47" width="50" height="14" rx="2" fill={step === 2 ? "#3a2f17" : C.bg}
        stroke={step === 2 ? C.hi : C.line} strokeWidth={step === 2 ? 2 : 1} />
      <text x="275" y="57" fontSize="7.5" textAnchor="middle" fill={step === 2 ? C.hi : C.text}>Generate</text>
      <rect x="110" y="68" width="140" height="14" rx="2" fill={C.bg} stroke={C.line} />
      <text x="114" y="78" fontSize="6.5" fill={step === 3 ? C.text : C.dim} fontFamily="monospace">
        {step === 3 ? "eNrtfWl327iS6Hf_Fh…" : "Code"}
      </text>
      <rect x="256" y="68" width="44" height="14" rx="2" fill={step === 3 ? "#3a2f17" : C.bg}
        stroke={step === 3 ? C.hi : C.line} strokeWidth={step === 3 ? 2 : 1} />
      <text x="278" y="78" fontSize="7.5" textAnchor="middle" fill={step === 3 ? C.hi : C.dim}>Copy</text>
    </g>
  );
}

function Paste() {
  return (
    <svg viewBox="0 0 320 180" className="tut-img" role="img">
      <rect x="0.5" y="0.5" width="319" height="179" rx="6" fill={C.bg} stroke={C.line} />
      <text x="14" y="24" fontSize="11" fontWeight="700" fill={C.hi}>Upgrade Oracle</text>
      <rect x="12" y="36" width="296" height="130" rx="4" fill={C.panel} stroke={C.line} />
      <text x="22" y="52" fontSize="7" fill={C.text}>Código da build do Path of Building</text>
      <rect x="22" y="58" width="276" height="44" rx="3" fill={C.bg} stroke={C.hi} strokeWidth="2" />
      <text x="28" y="72" fontSize="6.5" fill={C.text} fontFamily="monospace">eNrtfWl327iS6Hf_Fh…</text>
      <text x="292" y="96" fontSize="7" textAnchor="end" fill={C.hi}>Ctrl+V</text>
      <rect x="22" y="112" width="70" height="16" rx="3" fill={C.hi} />
      <text x="57" y="123" fontSize="7.5" textAnchor="middle" fill="#1a1611" fontWeight="700">Importar build</text>
    </svg>
  );
}

const STEPS = [
  {
    title: "Abra a build no Path of Building",
    text: "No Path of Building (versão PoE2), abra a sua build e clique em “Import/Export Build”, no canto superior esquerdo.",
    img: (
      <Frame>
        <Sidebar highlight />
        <rect x="102" y="26" width="210" height="146" rx="3" fill={C.panel} stroke={C.line} />
      </Frame>
    ),
  },
  {
    title: "Gere o código",
    text: "Na seção “Build Sharing”, clique em “Generate”.",
    img: (
      <Frame>
        <Sidebar />
        <Sharing step={2} />
      </Frame>
    ),
  },
  {
    title: "Copie",
    text: "O código aparece no campo ao lado. Clique em “Copy” (o PoB limpa o campo depois de copiar; é normal).",
    img: (
      <Frame>
        <Sidebar />
        <Sharing step={3} />
      </Frame>
    ),
  },
  {
    title: "Cole aqui",
    text: "Volte para o Upgrade Oracle, cole no campo acima com Ctrl+V e clique em “Importar build”.",
    img: <Paste />,
  },
];

export function Tutorial({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  return (
    <details className="tutorial" open={open}>
      <summary
        onClick={(e) => {
          e.preventDefault();
          onToggle();
        }}
      >
        Como pegar o código da build no Path of Building
      </summary>
      <ol className="tut-steps">
        {STEPS.map((s, i) => (
          <li key={i}>
            {s.img}
            <strong>
              {i + 1}. {s.title}
            </strong>
            <span className="muted">{s.text}</span>
          </li>
        ))}
      </ol>
    </details>
  );
}
