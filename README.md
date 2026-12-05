# Upgrade Oracle

App desktop para Path of Exile 2: você importa o personagem da sua conta ou cola o código da build do Path of Building, e o app busca no trade itens que melhoram a build, simula cada troca no próprio PoB e mostra uma lista ordenada por custo-benefício.

> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Estado: Fase 1 (app desktop)

O app em `app/` (Tauri 2 + React) já faz o fluxo inteiro: colar o código, ver a build, escolher slots e liga, buscar no trade e ver a lista ordenada por custo-benefício. Clicar num item abre a busca no site do trade.

```sh
cd app
npm install
UO_LUAJIT=/caminho/do/luajit npm run tauri dev
```

Variáveis do app:

| Variável | Para quê |
|---|---|
| `UO_LUAJIT` | executável do LuaJIT (padrão: `luajit` no PATH) |
| `UO_POB_DIR` | outra cópia do PoB-PoE2 (padrão: `vendor/PathOfBuilding-PoE2`) |
| `UO_CONTACT` | contato no User-Agent, como a GGG pede (padrão: o link do repositório) |
| `UO_OFFLINE_FETCH` | só para desenvolvimento: responde toda busca com um JSON salvo do trade, ex. `fixtures/trade2-fetch-boots.json` |

Testes: `cd app/src-tauri && cargo test` (os testes que precisam do LuaJIT rodam com `cargo test -- --include-ignored`).

Como funciona cada slot:

1. O PoB calcula quais mods ajudam a build e monta a busca ponderada (`trade_query`).
2. Sem login a busca ponderada é recusada, então ela vira uma busca `count`: pelo menos 3 dos 8 mods de maior impacto, ordenada pelo menor preço (`trade::weighted_to_count`).
3. Os 20 primeiros anúncios são baixados (2 fetches), convertidos em itens do PoB e simulados no slot.
4. Pontuação = (% DPS × peso DPS + % EHP × peso defesa) ÷ preço em exalt. Avisos quando uma resistência sai do teto ou falta atributo para os requisitos.
5. A fila respeita os cabeçalhos `X-Rate-Limit-*`, deixa uma requisição de folga em cada janela e para tudo em caso de 429 ou falta de conexão.

Instalador Windows: o workflow `.github/workflows/windows.yml` compila o LuaJIT (no mesmo commit que o PoB usa) e o `lua-utf8`, roda os testes com o PoB no Windows e gera o instalador NSIS como artefato `upgrade-oracle-windows`. O `scripts/stage-engine.mjs` copia para o app só o que o PoB precisa para calcular (sem imagens: ~50 MB em vez de ~400 MB).

Publicar uma versão: aumente `version` em `app/src-tauri/tauri.conf.json`, `app/src-tauri/Cargo.toml` e `app/package.json` e envie o commit para a branch `release`. O workflow gera o instalador assinado e cria a release `vX.Y.Z` com o `latest.json`; quem já tem o app recebe a atualização ao abrir.

Pendências conhecidas: a cotação das moedas é uma tabela fixa e aproximada (`analysis::default_rates`).

## Importar o personagem da conta

Na aba "Da sua conta" o app entra na conta do Path of Exile pelo login oficial da GGG (OAuth 2.1, cliente público com PKCE, o mesmo tipo de login do Path of Building), lista os personagens de PoE2 (`GET /character/poe2`) e importa o escolhido (`/character/poe2/{nome}`) com o próprio importador do PoB (`load_character` em `engine/bridge.lua`, que chama a aba Import do PoB). O botão "Atualizar da conta" busca o personagem de novo depois de jogar. Colar o código continua na aba "Colar código do PoB".

A senha só é digitada na página da GGG, no navegador. O app guarda os tokens (acesso por 10 horas, renovação por 7 dias) em `poe-account.json` na pasta de configuração e só os envia a pathofexile.com.

Falta a GGG aprovar o app: ela [não está aceitando cadastros novos](https://www.pathofexile.com/developer/docs) agora. Quando aprovar:

1. Cadastrar o app como **cliente público** com escopos `account:profile` e `account:characters` e redirecionamento `http://127.0.0.1:49515/callback`.
2. Pôr o client id na variável do repositório `UO_OAUTH_CLIENT_ID` (Settings > Secrets and variables > Actions > Variables). Não é segredo.
3. Publicar uma versão nova. Sem o client id, a aba mostra "aguardando aprovação da GGG".

Para testar localmente: `UO_OAUTH_CLIENT_ID=... UO_OAUTH_PORT=49515 npm run tauri dev`. O personagem de exemplo em `fixtures/character-ranger.json` (feito por `poc/make-character-fixture.lua`) testa o importador sem rede.

## Oráculo de itens (Alt+P)

Com o mouse sobre um item no jogo, aperte **Alt+P** (dá para trocar nos ajustes do Oráculo). O app envia uma vez o Ctrl+Alt+C do próprio jogo, lê o item da área de transferência, devolve o que estava lá antes e abre uma janela flutuante com a análise. O atalho só age quando a janela do jogo está em foco; nada lê a memória do jogo nem automatiza ações. Também dá para colar o texto do item na aba "Oráculo de itens".

Como funciona:

1. **Leitura** (`engine/craft.lua`): o PoB lê o item. Na cópia avançada (Ctrl+Alt+C) cada mod vem com prefixo/sufixo e tier; na cópia simples o Oráculo deduz pelo texto e pela faixa de valores. Cliente em português: o texto é traduzido para inglês com as listas de mods e bases do próprio site de trade (`/api/trade2/data/stats` e `items` em www e br.pathofexile.com, guardadas em cache por 3 dias) e os mods voltam para o português na tela (`app/src-tauri/src/i18n.rs`).
2. **Valor de cada mod**: para cada mod que ainda pode cair na base (dentro do nível do item), o PoB simula o item com esse mod na build importada e mede DPS, vida efetiva e velocidade de movimento. Sem build importada, o valor é a qualidade do tier.
3. **Chances** (`app/src-tauri/src/craft.rs`): 4.000 simulações por caminho (Exaltado normal/Maior/Perfeito, presságios Sinistro/Destro e de Exaltação Maior, Caos, Caos com Desbaste, Anulação, Régio, essências e Divino), com as regras do patch 0.5: pisos de nível 35/50 das versões Maior/Perfeita (44/70 para Transmutação e Aumento), famílias que não se repetem, mods fraturados que não saem e o nível exigido de 80% do maior nível de mod.
4. **Dicas**: melhor custo-benefício, maior chance de item excelente (60% do caminho até o item ideal para a build), qual lado mirar com presságio, chance de acertar cada mod desejado, alertas de Caos em item bom e de nível exigido acima do personagem.

Limitações: a GGG não publica a chance real de cada mod no PoE2 (os arquivos só dizem se o mod pode cair). O Oráculo usa pesos estimados (os 3 melhores tiers de cada família valem 25%, 50% e 75% dos demais), marcados como estimativa na tela. Preços das moedas são uma tabela aproximada (`craft::default_craft_rates`).

Testes: `cargo test` cobre tradução, regras e chances; `cargo test -- --include-ignored` também lê os itens de `fixtures/items/` no PoB. `cd poc && node craft-demo.mjs ../fixtures/items/boots-advanced.txt` mostra a análise do engine no terminal.

## Fase 0 (prova de conceito)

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
- **Logado** (testado no Chrome em 5 dez 2026): a busca ponderada completa do PoB (17 mods) é aceita. Limites: busca `Account 3:5:60` mais `Ip 8:10:60,15:60:120,60:300:1800`; fetch `Account 6:4:10` mais `Ip 12:4:60,16:12:60,100:300:300`. O app respeita os dois conjuntos ao mesmo tempo.
- O site fica atrás de uma verificação "você é humano" (Cloudflare). O Chrome normal passa; o navegador embutido do Claude travou nela. Falta testar se a janela de login do app (WebView2 no Windows) e as chamadas diretas do app passam.
- Estratégia: sem login, usar um grupo `count` com os mods de maior peso que o PoB calculou e reordenar localmente com o simulador; com login, usar a soma ponderada do PoB direto.

## Segurança e privacidade

- **Login:** a senha é digitada só na página oficial da GGG, numa janela própria. O app lê apenas o cookie de sessão (`POESESSID`), mantém na memória e envia somente para `https://www.pathofexile.com`. O cliente HTTP não segue redirecionamentos, então o cookie nunca vai para outro endereço. "Sair" apaga o cookie.
- **Janela de login sem acesso ao app:** só a janela principal tem permissões do Tauri; páginas externas não conseguem chamar comandos do app. A janela principal tem CSP restrita.
- **Atualizações assinadas:** o app só instala atualizações assinadas com a chave do projeto. A chave privada fica apenas no segredo `TAURI_SIGNING_PRIVATE_KEY` do GitHub e nunca no repositório.
- **Dados de teste:** `fixtures/` tem uma build criada no próprio PoB e anúncios públicos do trade com nomes de conta trocados por `x`.
