# Upgrade Oracle

App desktop para Path of Exile 2: você cola o código da build do Path of Building, e o app busca no trade itens que melhoram a build, simula cada troca no próprio PoB e mostra uma lista ordenada por custo-benefício.

> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Estado: Fase 0 (prova de conceito)

| Peça | Estado |
|---|---|
| Rodar o PoB-PoE2 sem interface (LuaJIT) | ✅ `engine/bridge.lua`, sobe em ~2 s |
| Ler código de build | ✅ `poc/buildcode.mjs` (base64 URL-safe + zlib → XML) |
| Simular troca de item e ler diferença | ✅ ~10 ms por item via `GetMiscCalculator` do PoB |
| Gerar a busca do trade por slot | ✅ usa o gerador de "soma ponderada" do próprio PoB (~0,2 s por slot) |
| Converter anúncio do trade2 em item do PoB | ✅ reaproveita o conversor do PoB |
| Busca e fetch reais no trade2 | ✅ testados no navegador (ver abaixo) |
| App Tauri + React | Fase 1 |

## Como rodar

Requisitos: Node 20+, LuaJIT 2.1 **recente** (o PoB-PoE2 usa `+=`, que só existe no LuaJIT de 2026 em diante; o pacote do Ubuntu é velho demais) e o módulo C `lua-utf8`.

```sh
git clone --recursive <repo>
# Linux/macOS: compilar LuaJIT no commit que o PoB usa
git clone https://github.com/LuaJIT/LuaJIT && cd LuaJIT && git checkout 2460b3ff93a1c955de3d62cfc825de7d68dc272e && make && sudo make install
# lua-utf8: https://github.com/starwing/luautf8 (compilar lutf8lib.c como lua-utf8.so)

cd poc
npm run compare    # importa a build de exemplo e compara 3 botas
npm run query      # gera a busca do trade para cada slot
npm run listings   # converte anúncios reais do trade2 e ranqueia
```

Variáveis: `LUAJIT` (caminho do executável), `LUA_CPATH` (onde está o `lua-utf8.so`), `POB_DIR` (outra cópia do PoB).

No Windows, o próprio release do PoB já traz `lua51.dll` e `lua-utf8.dll`; o app empacotado vai usar esses binários.

## Protocolo do engine

`engine/run-engine.sh` sobe o bridge. Uma requisição JSON por linha no stdin, uma resposta por linha no stdout (`{"id", "result"}` ou `{"id", "error"}`). Logs do PoB vão para o stderr.

| Método | Parâmetros | Retorno |
|---|---|---|
| `load_build` | `xml` | classe, skill principal, stats, itens por slot |
| `compare` | `slot`, `items[]` (texto do item) | stats base e, para cada item, stats e diferença |
| `trade_query` | `slot`, `statWeights?`, `maxPrice?`, `tradeType?` | corpo `query` da busca trade2 |
| `convert_listings` | `json` (resposta do `/api/trade2/fetch`) | itens em texto do PoB + preço |
| `stats`, `items`, `socket_groups`, `save_xml` | | |

## O que aprendemos sobre o trade2 (5 dez 2026, sem login)

- Busca: `x-rate-limit-ip: 5:10:60,15:60:300,30:300:1800,600:21600:3600` (requisições:janela:punição em segundos). Ou seja, 15 buscas por minuto e 30 a cada 5 minutos.
- Fetch: `12:4:10,16:12:300,50:300:300,1000:21600:1800`, até 10 itens por fetch.
- **A busca de soma ponderada ("weight") é recusada sem login** ("Query is too complex... Logging in will increase this limit"), mesmo com 3 mods. Buscas `and` e `count` com 8 mods funcionam sem login.
- Estratégia: sem login, usar um grupo `count` com os mods de maior peso que o PoB calculou e reordenar localmente com o simulador; com login, usar a soma ponderada do PoB direto.
