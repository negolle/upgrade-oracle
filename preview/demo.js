// Preview only: plays a sample session (import a build, run a search).
(() => {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const until = async (fn) => { for (let i = 0; i < 100; i++) { const v = fn(); if (v) return v; await wait(100); } };
  const btn = (t) => [...document.querySelectorAll("button")].find((b) => b.textContent.includes(t));
  (async () => {
    const code = await until(() => document.querySelector("#code"));
    const proto = code.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(code, "eNrtfWl327iS6Hf_Fh_preview");
    code.dispatchEvent(new Event("input", { bubbles: true }));
    (await until(() => btn("Importar build"))).click();
    (await until(() => btn("Buscar upgrades"))).click();
    await wait(300);
    const E = window.__emit, ups = window.__UPGRADES;
    E("analysis", { kind: "slotDone", slot: "Weapon 1", found: 1, checked: 20 });
    E("analysis", { kind: "slotDone", slot: "Helmet", found: 1, checked: 20 });
    E("analysis", { kind: "slotDone", slot: "Gloves", found: 1, checked: 20 });
    E("analysis", { kind: "slotDone", slot: "Boots", found: 2, checked: 20 });
    E("analysis", { kind: "slotDone", slot: "Ring 1", found: 1, checked: 20 });
    E("analysis", { kind: "slotError", slot: "Amulet", message: "trade recusou a busca" });
    for (const u of ups) E("analysis", { kind: "result", upgrade: u });
    E("analysis", { kind: "slot", slot: "Belt", message: "simulando 20 anúncios…" });
  })();
})();
