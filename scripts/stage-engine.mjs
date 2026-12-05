// Copies what the packaged app needs to run Path of Building into
// app/src-tauri/resources/engine/:
//   bridge.lua            our JSON bridge
//   pob/src, pob/runtime/lua   PoB's Lua code and data, without images (~50 MB instead of ~400 MB)
//   bin/                  LuaJIT and lua-utf8 binaries, copied from UO_ENGINE_BIN if set
// Run from anywhere: node scripts/stage-engine.mjs
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const pob = path.join(root, "vendor", "PathOfBuilding-PoE2");
const out = path.join(root, "app", "src-tauri", "resources", "engine");
const SKIP = [".png", ".jpg", ".zst"];

if (!fs.existsSync(path.join(pob, "src", "HeadlessWrapper.lua"))) {
  console.error("PoB não encontrado. Rode: git submodule update --init");
  process.exit(1);
}

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

let files = 0;
function copyTree(from, to) {
  for (const entry of fs.readdirSync(from, { withFileTypes: true })) {
    const src = path.join(from, entry.name);
    const dst = path.join(to, entry.name);
    if (entry.isDirectory()) copyTree(src, dst);
    else if (!SKIP.some((ext) => entry.name.endsWith(ext))) {
      fs.mkdirSync(to, { recursive: true });
      fs.copyFileSync(src, dst);
      files++;
    }
  }
}

copyTree(path.join(pob, "src"), path.join(out, "pob", "src"));
copyTree(path.join(pob, "runtime", "lua"), path.join(out, "pob", "runtime", "lua"));
for (const f of ["bridge.lua", "craft.lua"]) fs.copyFileSync(path.join(root, "engine", f), path.join(out, f));
for (const f of ["LICENSE.md", "manifest.xml"]) fs.copyFileSync(path.join(pob, f), path.join(out, "pob", f));

const bin = process.env.UO_ENGINE_BIN;
fs.mkdirSync(path.join(out, "bin"), { recursive: true });
if (bin) {
  for (const name of fs.readdirSync(bin)) fs.copyFileSync(path.join(bin, name), path.join(out, "bin", name));
  console.log(`binários do LuaJIT copiados de ${bin}`);
} else {
  fs.writeFileSync(path.join(out, "bin", "README.txt"), "Sem binários: o app usa o luajit do PATH ou UO_LUAJIT.\n");
}
console.log(`engine preparado em ${out} (${files} arquivos)`);
