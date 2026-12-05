// How to bring a build from Path of Building (PoE2), step by step.
//
// The pictures are drawings of PoB's own screens (black background, grey frames, white
// text), not screenshots, so they stay sharp at any size. Labels match PoB-PoE2 0.23:
// "Import/Export Build", "Character Import", "Authorize with Path of Exile", "Start",
// "Passive Tree and Jewels", "Items and Skills", "Save", "Build Sharing", "Generate", "Copy".

import { useState } from "react";

type Track = "account" | "code";

const P = {
  bg: "#000",
  panel: "#0a0a0a",
  frame: "#7a7a7a",
  btn: "#000",
  btnLine: "#9a9a9a",
  text: "#f0f0f0",
  dim: "#9a9a9a",
  ok: "#33ff77",
  hi: "#e3c47e",
};

/** Gold ring and numbered seal over the control to click. */
function Mark({ x, y, w, h, n, at }: { x: number; y: number; w: number; h: number; n?: number; at?: [number, number] }) {
  const [bx, by] = at ?? [x + w + 2, y - 6];
  return (
    <g>
      <rect x={x - 4} y={y - 4} width={w + 8} height={h + 8} rx="4" fill="none" stroke={P.hi} strokeWidth="2.5" />
      <rect x={x - 4} y={y - 4} width={w + 8} height={h + 8} rx="4" fill="none" stroke={P.hi} strokeWidth="8" opacity=".18" />
      {n != null && (
        <g transform={`translate(${bx} ${by})`}>
          <circle r="11" fill={P.hi} stroke="#000" strokeWidth="2" />
          <text y="4.5" fontSize="13" fontWeight="700" textAnchor="middle" fill="#17120a">{n}</text>
        </g>
      )}
    </g>
  );
}

function Btn({ x, y, w, label, h = 20, dim }: { x: number; y: number; w: number; label: string; h?: number; dim?: boolean }) {
  return (
    <g>
      <rect x={x} y={y} width={w} height={h} fill={P.btn} stroke={P.btnLine} />
      <text x={x + w / 2} y={y + h / 2 + 4.5} fontSize="12" textAnchor="middle" fill={dim ? P.dim : P.text}>{label}</text>
    </g>
  );
}

function Drop({ x, y, w, label }: { x: number; y: number; w: number; label: string }) {
  return (
    <g>
      <rect x={x} y={y} width={w} height={20} fill={P.btn} stroke={P.btnLine} />
      <text x={x + 5} y={y + 14.5} fontSize="12" fill={P.text}>{label}</text>
      <path d={`M${x + w - 15} ${y + 7}h9l-4.5 6z`} fill={P.text} />
    </g>
  );
}

function Section({ x, y, w, h, title }: { x: number; y: number; w: number; h: number; title: string }) {
  return (
    <g>
      <rect x={x} y={y} width={w} height={h} fill={P.panel} stroke={P.frame} />
      <rect x={x + 6} y={y - 8} width={title.length * 6.6 + 8} height={15} fill={P.bg} stroke={P.frame} />
      <text x={x + 10} y={y + 3.5} fontSize="11.5" fill={P.text}>{title}</text>
    </g>
  );
}

/** PoB's window: top bar and the left column with the tab buttons. */
function PobWindow({ children, tabMark, saveMark }: { children?: React.ReactNode; tabMark?: number; saveMark?: number }) {
  return (
    <svg viewBox="0 0 640 300" className="tut-img" role="img" aria-label="Tela do Path of Building">
      <rect width="640" height="300" fill={P.bg} />
      <rect width="640" height="22" fill="#141414" />
      <text x="8" y="15" fontSize="11" fill={P.dim}>Path of Building (PoE2)</text>
      <Btn x={8} y={28} w={52} label="<< Back" />
      <Btn x={66} y={28} w={42} label="Save" />
      <Btn x={114} y={28} w={58} label="Save As" dim />
      <text x={182} y={42} fontSize="12" fill={P.text}>Current build:</text>
      <rect x={262} y={28} width={96} height={20} fill={P.btn} stroke={P.frame} />
      <text x={267} y={42} fontSize="12" fill={P.text}>Minha build</text>
      {saveMark != null && <Mark x={66} y={28} w={42} h={20} n={saveMark} />}
      <line x1="0" y1="54" x2="640" y2="54" stroke="#2a2a2a" />
      <rect x={4} y={60} width={150} height={236} fill={P.bg} />
      <Btn x={8} y={64} w={104} label="Import/Export Build" />
      <Btn x={116} y={64} w={36} label="Notes" />
      <Btn x={8} y={88} w={34} label="Tree" />
      <Btn x={46} y={88} w={34} label="Skills" />
      <Btn x={84} y={88} w={32} label="Items" />
      <Btn x={120} y={88} w={32} label="Calcs" />
      {[0, 1, 2, 3, 4, 5, 6].map((i) => (
        <rect key={i} x={10} y={124 + i * 16} width={40 + ((i * 37) % 60)} height={7} fill="#2a2a2a" />
      ))}
      {tabMark != null && <Mark x={8} y={64} w={104} h={20} n={tabMark} at={[14, 54]} />}
      <line x1="158" y1="54" x2="158" y2="300" stroke="#2a2a2a" />
      {children}
    </svg>
  );
}

function AuthorizeStep() {
  return (
    <PobWindow tabMark={1}>
      <Section x={172} y={74} w={452} h={60} title="Character Import" />
      <text x={180} y={96} fontSize="12" fill={P.text}>Character import status: <tspan fill="#ffd34d">Not authenticated</tspan></text>
      <Btn x={180} y={104} w={180} label="Authorize with Path of Exile" />
      <Mark x={180} y={104} w={180} h={20} n={2} at={[380, 114]} />
      <Section x={172} y={154} w={452} h={130} title="Build Sharing" />
      <text x={180} y={176} fontSize="12" fill={P.dim}>Generate a code to share this build…</text>
    </PobWindow>
  );
}

function CharacterStep() {
  return (
    <PobWindow>
      <Section x={172} y={74} w={452} h={212} title="Character Import" />
      <text x={180} y={96} fontSize="12" fill={P.text}>Character import status: <tspan fill={P.ok}>Authenticated</tspan></text>
      <text x={180} y={116} fontSize="12" fill={P.text}>Choose character to import data from:</text>
      <text x={180} y={138} fontSize="12" fill={P.text}>League:</text>
      <Drop x={228} y={125} w={130} label="Rise of the Abyssal" />
      <Drop x={180} y={152} w={300} label="MeuPersonagem (Deadeye, nível 92)" />
      <Mark x={180} y={125} w={300} h={47} n={1} at={[500, 148]} />
      <text x={180} y={204} fontSize="12" fill={P.text}>Import:</text>
      <Btn x={228} y={190} w={150} label="Passive Tree and Jewels" />
      <Mark x={228} y={190} w={150} h={20} n={2} at={[398, 200]} />
      <Btn x={228} y={226} w={110} label="Items and Skills" />
      <Mark x={228} y={226} w={110} h={20} n={3} at={[358, 236]} />
      <text x={420} y={204} fontSize="11" fill={P.dim}>Delete jewels: ☑</text>
      <text x={380} y={240} fontSize="11" fill={P.dim}>Delete skills: ☑   Delete equipment: ☑</text>
    </PobWindow>
  );
}

function SaveStep() {
  return (
    <PobWindow saveMark={1}>
      <Section x={172} y={74} w={452} h={60} title="Character Import" />
      <text x={180} y={96} fontSize="12" fill={P.text}>Character import status: <tspan fill={P.ok}>Authenticated</tspan></text>
      <rect x={210} y={130} width={380} height={138} fill="#101010" stroke={P.btnLine} strokeWidth="2" />
      <rect x={210} y={130} width={380} height={20} fill="#1c1c1c" />
      <text x={400} y={144} fontSize="12" textAnchor="middle" fill={P.text}>Save As</text>
      <text x={400} y={170} fontSize="12" textAnchor="middle" fill={P.text}>Enter new build name:</text>
      <rect x={232} y={178} width={336} height={20} fill={P.btn} stroke={P.btnLine} />
      <text x={238} y={192} fontSize="12" fill={P.text}>MeuPersonagem</text>
      <Mark x={232} y={178} w={336} h={20} n={2} />
      <Btn x={318} y={236} w={70} label="Save" />
      <Mark x={318} y={236} w={70} h={20} n={3} />
      <Btn x={412} y={236} w={70} label="Cancel" />
    </PobWindow>
  );
}

function GenerateStep({ copy }: { copy?: boolean }) {
  return (
    <PobWindow tabMark={copy ? undefined : 1}>
      <Section x={172} y={74} w={452} h={40} title="Character Import" />
      <Section x={172} y={134} w={452} h={150} title="Build Sharing" />
      <text x={180} y={158} fontSize="12" fill={P.text}>Generate a code to share this build with other users:</text>
      <Btn x={512} y={145} w={70} label="Generate" />
      {!copy && <Mark x={512} y={145} w={70} h={20} n={2} />}
      <rect x={180} y={176} width={230} height={20} fill={P.btn} stroke={P.btnLine} />
      <text x={186} y={190} fontSize="12" fill={copy ? P.text : P.dim} fontFamily="ui-monospace, Consolas, monospace">
        {copy ? "eNrtfWl327iS6Hf_Fh…" : "Code"}
      </text>
      <Btn x={416} y={176} w={50} label="Copy" dim={!copy} />
      {copy && <Mark x={416} y={176} w={50} h={20} n={1} />}
      <Drop x={472} y={176} w={80} label="Maxroll" />
      <text x={180} y={216} fontSize="11" fill={P.dim}>To import a build, enter URL or code here:</text>
    </PobWindow>
  );
}

/** The app's own import box, drawn in its colors. */
function AppStep({ track }: { track: Track }) {
  const C = { bg: "#080706", panel: "#100e0c", line: "#3a3126", ink: "#c9c0af", dim: "#6c6457", gold: "#d4bd8a" };
  return (
    <svg viewBox="0 0 640 300" className="tut-img" role="img" aria-label="Tela do Upgrade Oracle">
      <rect width="640" height="300" fill={C.bg} />
      <text x="20" y="34" fontSize="17" fontFamily="Cinzel Variable, serif" letterSpacing="2" fill={C.gold}>UPGRADE ORACLE</text>
      <rect x="20" y="52" width="600" height="232" fill={C.panel} stroke={C.line} />
      <rect x="36" y="68" width="200" height="26" fill={track === "account" ? "#1b160f" : C.panel} stroke={C.line} />
      <text x="136" y="85" fontSize="12.5" textAnchor="middle" fill={track === "account" ? C.gold : C.ink}>Builds do Path of Building</text>
      <rect x="236" y="68" width="120" height="26" fill={track === "code" ? "#1b160f" : C.panel} stroke={C.line} />
      <text x="296" y="85" fontSize="12.5" textAnchor="middle" fill={track === "code" ? C.gold : C.ink}>Colar código</text>
      {track === "account" ? (
        <g>
          {[
            ["MeuPersonagem", "Deadeye · nível 92", "agora"],
            ["Ranger campanha", "Ranger · nível 41", "há 3 dias"],
            ["Teste de arco", "Deadeye · nível 88", "há 12 dias"],
          ].map(([name, sub, when], i) => (
            <g key={name} transform={`translate(36 ${108 + i * 54})`}>
              <rect width="568" height="46" fill={i === 0 ? "#18130d" : "#0b0a08"} stroke={i === 0 ? "#6a5534" : C.line} />
              <text x="14" y="20" fontSize="14" fill={i === 0 ? C.gold : C.ink}>{name}</text>
              <text x="14" y="37" fontSize="11.5" fill={C.dim}>{sub} · salva {when}</text>
              <rect x="470" y="11" width="84" height="24" fill="#241c12" stroke="#6a5534" />
              <text x="512" y="27.5" fontSize="12" textAnchor="middle" fill={C.gold}>Importar</text>
            </g>
          ))}
          <Mark x={506} y={119} w={84} h={24} n={1} />
        </g>
      ) : (
        <g>
          <Mark x={236} y={68} w={120} h={26} n={1} />
          <rect x="36" y="112" width="568" height="96" fill="#070606" stroke="#6a5534" strokeWidth="1.5" />
          <text x="48" y="134" fontSize="12" fill={C.ink} fontFamily="ui-monospace, Consolas, monospace">eNrtfWl327iS6Hf_Fh…</text>
          <text x="592" y="198" fontSize="12" textAnchor="end" fill={C.gold}>Ctrl+V</text>
          <Mark x={36} y={112} w={568} h={96} n={2} />
          <rect x="36" y="228" width="140" height="32" fill="#2a2014" stroke="#6a5534" />
          <text x="106" y="249" fontSize="13" textAnchor="middle" fill={C.gold}>Importar build</text>
          <Mark x={36} y={228} w={140} h={32} n={3} />
        </g>
      )}
    </svg>
  );
}

type Step = { title: string; text: React.ReactNode; img: React.ReactNode };

const ACCOUNT: Step[] = [
  {
    title: "Entre com a sua conta no Path of Building",
    text: (
      <>
        Abra o Path of Building (versão PoE2) e clique em <b>Import/Export Build</b> (1). Em “Character Import”, clique em{" "}
        <b>Authorize with Path of Exile</b> (2). O site oficial abre no navegador: entre com a sua conta e clique em
        “Authorize”. É só na primeira vez; depois o PoB mostra <i>Authenticated</i>.
      </>
    ),
    img: <AuthorizeStep />,
  },
  {
    title: "Importe o personagem",
    text: (
      <>
        Deixe o realm em <b>PoE2</b> e clique em <b>Start</b>. Escolha a liga e o personagem (1), clique em{" "}
        <b>Passive Tree and Jewels</b> (2) e depois em <b>Items and Skills</b> (3). O PoB traz a árvore, os itens e as gemas
        que o personagem usa agora.
      </>
    ),
    img: <CharacterStep />,
  },
  {
    title: "Salve a build",
    text: (
      <>
        Clique em <b>Save</b> no alto (1) ou aperte Ctrl+S. Na primeira vez o PoB pede um nome: use o do personagem (2) e
        clique em Save (3).
      </>
    ),
    img: <SaveStep />,
  },
  {
    title: "Escolha a build aqui",
    text: (
      <>
        Volte ao Upgrade Oracle: a build aparece em <b>Builds do Path of Building</b>, com a mais recente no topo. Clique em{" "}
        <b>Importar</b> (1). Trocou de item no jogo? Importe de novo no PoB e salve: o app avisa e atualiza com um clique.
      </>
    ),
    img: <AppStep track="account" />,
  },
];

const CODE: Step[] = [
  {
    title: "Gere o código",
    text: (
      <>
        No Path of Building, abra a build, clique em <b>Import/Export Build</b> (1) e, em “Build Sharing”, clique em{" "}
        <b>Generate</b> (2).
      </>
    ),
    img: <GenerateStep />,
  },
  {
    title: "Copie",
    text: (
      <>
        O código aparece no campo ao lado. Clique em <b>Copy</b> (1). O PoB limpa o campo depois de copiar; é normal.
      </>
    ),
    img: <GenerateStep copy />,
  },
  {
    title: "Cole aqui",
    text: (
      <>
        No Upgrade Oracle, abra <b>Colar código</b> (1), cole com Ctrl+V (2) e clique em <b>Importar build</b> (3). Serve
        também para builds de guias e de amigos.
      </>
    ),
    img: <AppStep track="code" />,
  },
];

export function Tutorial({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  const [track, setTrack] = useState<Track>("account");
  const [index, setIndex] = useState(0);
  const steps = track === "account" ? ACCOUNT : CODE;
  const step = steps[Math.min(index, steps.length - 1)];
  const pick = (t: Track) => {
    setTrack(t);
    setIndex(0);
  };
  return (
    <details className="tutorial" open={open}>
      <summary
        onClick={(e) => {
          e.preventDefault();
          onToggle();
        }}
      >
        Como trazer a sua build do Path of Building
      </summary>
      <div className="tut">
        <div className="tut-tracks seg" role="tablist">
          <button className={track === "account" ? "on" : ""} onClick={() => pick("account")}>
            Do seu personagem <span className="tut-tag">recomendado</span>
          </button>
          <button className={track === "code" ? "on" : ""} onClick={() => pick("code")}>
            Por código
          </button>
        </div>
        <p className="muted small tut-intro">
          {track === "account"
            ? "O Path of Building entra na sua conta com o login oficial da GGG e copia o personagem. Você salva a build lá e escolhe aqui. Leva uns 2 minutos na primeira vez."
            : "Para uma build que não é do seu personagem, como a de um guia, ou se você já tem o código."}
        </p>
        <ol className="tut-nav">
          {steps.map((s, i) => (
            <li key={s.title}>
              <button className={i === index ? "on" : i < index ? "done" : ""} onClick={() => setIndex(i)}>
                <span className="tut-n">{i + 1}</span>
                {s.title}
              </button>
            </li>
          ))}
        </ol>
        <div className="tut-stage">
          {step.img}
          <div className="tut-text">
            <strong>
              {index + 1}. {step.title}
            </strong>
            <p>{step.text}</p>
            <div className="row">
              <button className="btn quiet small" disabled={index === 0} onClick={() => setIndex(index - 1)}>
                Anterior
              </button>
              {index < steps.length - 1 ? (
                <button className="btn small" onClick={() => setIndex(index + 1)}>
                  Próximo passo
                </button>
              ) : (
                <span className="muted small">Pronto. Qualquer dúvida, o passo 1 está aqui de novo.</span>
              )}
            </div>
          </div>
        </div>
      </div>
    </details>
  );
}
