import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { RARITY_COLOR, parseItemText, type ParsedItem } from "../lib/item";

type Anchor = { rect: DOMRect; content: ReactNode };
const Ctx = createContext<{ show: (el: Element, content: ReactNode) => void; hide: () => void } | null>(null);

/** One floating layer for all item tooltips, placed beside the hovered element. */
export function TooltipProvider({ children }: { children: ReactNode }) {
  const [anchor, setAnchor] = useState<Anchor | null>(null);
  const show = useCallback((el: Element, content: ReactNode) => setAnchor({ rect: el.getBoundingClientRect(), content }), []);
  const hide = useCallback(() => setAnchor(null), []);
  // The anchor's position goes stale once anything scrolls.
  useEffect(() => {
    window.addEventListener("scroll", hide, true);
    return () => window.removeEventListener("scroll", hide, true);
  }, [hide]);
  return (
    <Ctx.Provider value={{ show, hide }}>
      {children}
      {anchor && <Floating anchor={anchor} />}
    </Ctx.Provider>
  );
}

function Floating({ anchor }: { anchor: Anchor }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const { rect } = anchor;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    const gap = 12;
    let left = rect.right + gap;
    if (left + w > window.innerWidth - 8) left = rect.left - gap - w;
    if (left < 8) left = Math.max(8, Math.min(window.innerWidth - w - 8, rect.left + rect.width / 2 - w / 2));
    let top = rect.top + rect.height / 2 - h / 2;
    top = Math.max(8, Math.min(window.innerHeight - h - 8, top));
    setPos({ left, top });
  }, [anchor]);
  return (
    <div ref={ref} className="tooltip-layer" style={{ left: pos?.left ?? -9999, top: pos?.top ?? -9999 }}>
      {anchor.content}
    </div>
  );
}

export function useTooltip(content: () => ReactNode) {
  const ctx = useContext(Ctx);
  return {
    onMouseEnter: (e: React.MouseEvent) => ctx?.show(e.currentTarget, content()),
    onMouseLeave: () => ctx?.hide(),
    onFocus: (e: React.FocusEvent) => ctx?.show(e.currentTarget, content()),
    onBlur: () => ctx?.hide(),
  };
}

/** An item card in the style of an in-game tooltip, drawn from PoB item text. */
export function ItemCard({ raw, name, rarity, footer }: { raw: string; name?: string; rarity?: string; footer?: ReactNode }) {
  const it: ParsedItem = parseItemText(raw, name, rarity);
  const color = RARITY_COLOR[it.rarity];
  const twoLine = !!it.base;
  return (
    <div className={`item-card r-${it.rarity}`} style={{ "--rc": color } as React.CSSProperties}>
      <header className={twoLine ? "two" : ""}>
        <span className="t">{it.title}</span>
        {twoLine && <span className="t">{it.base}</span>}
      </header>
      <div className="body">
        {(it.properties.length > 0 || it.quality) && (
          <section className="props">
            {it.quality ? <div>Qualidade: <b>+{it.quality}%</b></div> : null}
            {it.properties.map((p) => {
              const [k, v] = p.split(": ");
              return <div key={p}>{k}: <b>{v}</b></div>;
            })}
          </section>
        )}
        {(it.levelReq || it.itemLevel) && (
          <section className="req">
            {it.levelReq ? <span>Requer nível <b>{it.levelReq}</b></span> : null}
            {it.itemLevel ? <span>Nível do item <b>{it.itemLevel}</b></span> : null}
          </section>
        )}
        {it.implicits.length > 0 && (
          <section className="implicit">
            {it.implicits.map((m, i) => <div key={i}>{m}</div>)}
          </section>
        )}
        {it.mods.length > 0 && (
          <section className="mods">
            {it.mods.map((m, i) => <div key={i} className={m.kind}>{m.text}</div>)}
          </section>
        )}
        {footer && <section className="foot">{footer}</section>}
      </div>
    </div>
  );
}
