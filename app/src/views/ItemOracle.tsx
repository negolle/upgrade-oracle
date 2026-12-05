import { FrameCorners } from "./PaperDoll";
import { Glyph, Sigil } from "../ui/icons";

/**
 * Home for the item analysis (Alt+P on an item in the game): crafting odds and tips.
 * The feature itself is built separately; this view is the space reserved for it.
 */
export function ItemOracle() {
  return (
    <section className="oracle frame">
      <FrameCorners />
      <div className="plaque"><span>Oráculo de itens</span></div>
      <div className="oracle-body">
        <Sigil className="oracle-sigil" />
        <h2>Aponte para um item e aperte <kbd>Alt</kbd> + <kbd>P</kbd></h2>
        <p className="muted">
          O Oráculo vai ler o item do chão, calcular a chance de ele melhorar com moedas de criação e sugerir o
          caminho para tirar o máximo dele, sempre de olho no nível exigido para o seu personagem continuar usando.
        </p>
        <div className="oracle-preview">
          <div className="op-slot">
            <span className="op-k"><Glyph.Eye /> Leitura</span>
            <span className="muted">Base, nível do item e mods que já vieram</span>
          </div>
          <div className="op-slot">
            <span className="op-k"><Glyph.Rune /> Chances</span>
            <span className="muted">Probabilidade de cada moeda acertar um mod que a build quer</span>
          </div>
          <div className="op-slot">
            <span className="op-k"><Glyph.Scroll /> Receita</span>
            <span className="muted">Sequência sugerida de moedas e avisos de requisito</span>
          </div>
        </div>
        <span className="soon">Em breve</span>
      </div>
    </section>
  );
}
