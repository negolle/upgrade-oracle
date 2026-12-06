# Upgrade Oracle

App desktop para Path of Exile 2: você cola o código da build do Path of Building, e o app busca no trade itens que melhoram a build, simula cada troca no próprio PoB e mostra uma lista ordenada por custo-benefício.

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

**Cenário do cálculo.** Quando a build deixa a aba Configuration do PoB no padrão, o PoB calcula como se o personagem estivesse no fim de jogo: penalidade de resistência de -60% e um chefe pináculo nível 82 como inimigo. Para um personagem ainda na campanha isso dá resistências negativas que ele não tem e DPS quase zero. O app usa a penalidade do ato pelo nível (Ato 1: 0%, depois -10% por ato) e um monstro comum do nível do personagem, e mostra esse cenário no cabeçalho da build; o que o jogador escolheu no PoB é mantido, e no fim de jogo fica tudo como o PoB (`applyProgressDefaults` no `engine/bridge.lua`). As regras do jogo que o app segue estão em [`docs/poe2-mecanicas.md`](docs/poe2-mecanicas.md).

Como funciona cada slot:

1. O PoB calcula quais mods ajudam a build e monta a busca ponderada (`trade_query`, com os mesmos pesos de DPS e vida efetiva da lista; o DPS é o Full DPS ou, se nenhuma habilidade estiver nele, o da habilidade principal), só com itens de nível exigido até o nível do personagem e até o orçamento (preço máximo em exalt equivalente).
2. **Atributos**: o app tira o item do espaço (mesma base, sem mods) e vê se a build continua cumprindo os requisitos de força, destreza e inteligência dos outros itens e gemas (`slot_needs` no `engine/bridge.lua`). Se faltar, a busca pede esse total no item novo (`pseudo.pseudo_total_strength` etc., que contam as runas também). No PoE2 um item ou gema cujo requisito deixa de ser cumprido para de funcionar, mas o PoB continua somando os stats dele, então sem isso o ganho mostrado seria falso. Se nenhum anúncio daquele nível tiver o atributo, a mesma busca roda sem ele e o item vem com o aviso de quanto falta.
3. **Três buscas por espaço** (`trade::Tier`), sempre do mais barato para o mais caro, porque o trade sem login só ordena por preço: *baratos* (pelo menos 3 dos 8 mods de maior impacto, cada um com a sua parte do valor do item atual), *fortes* (3 deles com rolagem típica, o meio da faixa do mod) e *excelentes* (3 deles 25% acima da típica). Cada busca traz o mais barato do seu nível, então a lista mostra o preço de cada degrau de upgrade em vez de só os 20 mais baratos. Pedir 4 ou 5 mods não achava nada no trade de verdade (dez 2026); subir a rolagem de 3 espalha bem os preços (296, 93 e 22 elmos para a build de teste). Com login, a busca ponderada do PoB vai direto: a mais barata acima do valor do item atual e as de maior soma ponderada dentro do orçamento e de um quinto dele (`sort: statgroup.0 desc`). Se a busca barata não achar nada, o app tenta de novo aceitando qualquer valor dos mods; se a forte não achar, a excelente não roda.
4. De cada busca, os 10 primeiros anúncios (1 fetch) são convertidos em itens do PoB e simulados no espaço. Anúncios repetidos entre as buscas são simulados uma vez só. Mods que o PoB não sabe ler aparecem no item ("o ganho real pode ser maior").
5. **Ganho** = % DPS × peso do dano + % vida efetiva × peso da defesa, tudo calculado pelo PoB na build (o mesmo cálculo da aba Calcs: increased somam entre si, more multiplicam, crítico, velocidade, penetração e resistência do inimigo pela configuração da build; vida efetiva com armadura, evasão, resistências, escudo e bloqueio).
6. **Custo-benefício** (`app/src/lib/rank.ts`, refeito no app sem buscar de novo quando o orçamento ou o ganho mínimo mudam) = ganho ÷ (preço em divine + 10% do orçamento). Os 10% são um custo fixo por compra: sem ele, "+1% por 1 ex" sempre passava na frente de "+30% por 3 div", porque 1 ex é uma fração minúscula de uma divine, e um espaço só aceita um item. Saem da lista principal (num bloco "fora da lista" que dá para abrir): ganho abaixo do ganho mínimo, acima do orçamento e itens superados por outro do mesmo espaço que custa o mesmo ou menos e ganha o mesmo ou mais. A lista também ordena por maior ganho e por menor preço.
7. **Melhor compra**: com o orçamento, o app escolhe no máximo um item por espaço com o maior ganho somado cujo preço total cabe no orçamento (mochila em passos de 0,05 div). Cada div gasto precisa render pelo menos 1% de ganho, então o plano não paga 2 div num item só 0,6% melhor que um de 0,1 div. Os ganhos são somados, o que fica um pouco abaixo do total real quando os multiplicadores se acumulam. Itens que quebram requisito de atributo não entram.
8. A fila respeita os cabeçalhos `X-Rate-Limit-*`, deixa uma requisição de folga em cada janela e para tudo se faltar conexão. Cada janela (10 s, 60 s, 5 min e 6 h nas buscas) é conferida com a contagem que o servidor deu para ela mais o que o app mandou depois; a conta de 6 horas não enche as janelas curtas. Um 429 com `Retry-After` de até 5 minutos é esperado uma vez (a barra mostra a espera) e a busca continua; um segundo 429 para tudo. Isso acontece porque o navegador divide o mesmo IP: cada "abrir no trade" é uma busca que o app não vê. Os alertas não esperam pelo limite: se a próxima busca teria de esperar, a rodada fica para depois, e cada rodada faz só a busca barata.
9. Embaixo da barra aparece o resultado de cada espaço (quantos anúncios, quantos upgrades ou o erro do trade).

Instalador Windows: o workflow `.github/workflows/windows.yml` compila o LuaJIT (no mesmo commit que o PoB usa) e o `lua-utf8`, roda os testes com o PoB no Windows e gera o instalador NSIS como artefato `upgrade-oracle-windows`. O `scripts/stage-engine.mjs` copia para o app só o que o PoB precisa para calcular (sem imagens: ~50 MB em vez de ~400 MB).

Publicar uma versão: aumente `version` em `app/src-tauri/tauri.conf.json`, `app/src-tauri/Cargo.toml` e `app/package.json` e envie o commit para a branch `release`. O workflow gera o instalador assinado e cria a release `vX.Y.Z` com o `latest.json`; quem já tem o app recebe a atualização ao abrir.

Preços: a cotação das moedas e dos únicos vem do poe.ninja (`app/src-tauri/src/prices.rs`). Como a documentação do poe.ninja pede que apps desktop não chamem a API de cada máquina, o workflow `.github/workflows/prices.yml` baixa tudo uma vez por hora (`scripts/prices-snapshot.mjs`) e publica um arquivo por liga na branch `prices`; o app lê esse arquivo e só vai direto ao poe.ninja (no máximo uma vez por hora) se ele faltar ou estiver velho. Sem conexão, usa o último preço guardado e, por fim, a tabela aproximada (`analysis::default_rates`). O agendamento só roda a partir da branch padrão do GitHub, então o `prices.yml` precisa estar também na `main`.

## Trazer a build (pasta do Path of Building ou código)

A tela inicial tem duas abas:

- **Builds do Path of Building**: lista as builds que o PoB-PoE2 salvou neste computador, a mais recente no topo (`app/src-tauri/src/pobfiles.rs`). A pasta é `Documentos\Path of Building (PoE2)\Builds` (a pasta Documentos real do Windows, inclusive quando está no OneDrive) ou a "Build save path" das opções do PoB, lida do `Settings.xml`. O arquivo salvo é o mesmo XML que vai dentro do código da build, então carrega igual. A lista é relida a cada 6 s e quando a janela volta ao foco; se a build importada for salva de novo no PoB, aparece "Atualizar build". Só arquivos `.xml` de dentro dessa pasta são lidos. `UO_POB_USER_DIR` troca a pasta (testes ou PoB portátil).
- **Colar código**: o código de "Build Sharing", como antes.

É assim que o personagem da conta chega ao app sem esperar a aprovação do login próprio na GGG: o PoB já tem o login oficial ("Authorize with Path of Exile"), importa o personagem e salva; o app lê o arquivo salvo. O app não usa nem lê o login do PoB. O tutorial (`app/src/Tutorial.tsx`) mostra os dois caminhos passo a passo, com desenhos das telas do PoB 0.23.

## Instalador

O instalador NSIS usa o modelo do Tauri com o tema do app (`app/src-tauri/nsis/`): fundo escuro e dourado em todas as páginas, imagens da lateral e do cabeçalho, ícone do app, textos em português (`PortugueseBR.nsh`) e "Upgrade Oracle X.Y.Z" no rodapé em vez de "Nullsoft Install System". O `installer.nsi` é uma cópia do modelo do tauri-bundler 2.11.0 (o do `@tauri-apps/cli` 2.13.0, fixado no `package.json`) com os trechos marcados "Upgrade Oracle"; ao atualizar o CLI, copie o modelo novo e reaplique esses trechos. As cores e a pintura de cada página ficam em `theme.nsh`.

## Painel do item (Alt+D)

Com o mouse sobre um item no jogo, aperte **Alt+D** (só com a mão esquerda; dá para trocar nos ajustes, apertando as teclas, e o app avisa se a combinação precisa das duas mãos ou briga com o jogo). O app envia uma vez o Ctrl+Alt+C do próprio jogo, lê o item da área de transferência, devolve o que estava lá antes e abre uma janela flutuante com tudo junto:

- **Preço**: moedas, presságios e essências pelo poe.ninja; únicos pelo poe.ninja (ou pelo trade, se ainda não estiverem lá); raros e mágicos por uma busca de itens parecidos no trade (mesma base e mesmos mods a partir de 90% dos valores; se vierem poucos, uma busca mais solta e depois qualquer base do mesmo tipo). O preço é a mediana dos mais baratos, sem os anúncios isca (`pricecheck.rs`).
- **Equipar?**: o PoB troca o item pelo que você usa e mostra DPS, vida efetiva, vida, escudo, resistências e velocidade (também para únicos).
- **Craft**: a nota e o melhor caminho do Oráculo, com o custo das moedas pela cotação do poe.ninja.
- **O que fazer com ele**: equipar, vender, craftar ou deixar para trás, em ordem.
- **Buscar parecidos no trade**: abre no site a mesma busca usada para o preço. O atalho só age quando a janela do jogo está em foco; nada lê a memória do jogo nem automatiza ações. Também dá para colar o texto do item na aba "Oráculo de itens".

Como funciona:

1. **Leitura** (`engine/craft.lua`): o PoB lê o item. Na cópia avançada (Ctrl+Alt+C) cada mod vem com prefixo/sufixo e tier; na cópia simples o Oráculo deduz pelo texto e pela faixa de valores. Cliente em português: o texto é traduzido para inglês com as listas de mods e bases do próprio site de trade (`/api/trade2/data/stats` e `items` em www e br.pathofexile.com, guardadas em cache por 3 dias) e os mods voltam para o português na tela (`app/src-tauri/src/i18n.rs`). A lista de bases em português do trade junta bases que têm o mesmo nome e fica mais curta que a inglesa; as duas são pareadas pelos únicos de cada grupo, e o que sobra sai de `app/src-tauri/data/names-pt-BR.tsv` (nomes do próprio jogo, gerados por `node scripts/names-ptbr.mjs`; rode de novo quando uma liga trouxer bases novas). Nos itens mágicos a base é procurada dentro do nome, entre o prefixo e o sufixo.
2. **Valor de cada mod**: para cada mod que ainda pode cair na base (dentro do nível do item), o PoB simula o item com esse mod na build importada e mede DPS, vida efetiva e velocidade de movimento. Sem build importada, o valor é a qualidade do tier.
3. **Chances** (`app/src-tauri/src/craft.rs`): 4.000 simulações por caminho (Exaltado normal/Maior/Perfeito, presságios Sinistro/Destro e de Exaltação Maior, Caos, Caos com Desbaste, Anulação, Régio, essências e Divino), com as regras do patch 0.5: pisos de nível 35/50 das versões Maior/Perfeita (44/70 para Transmutação e Aumento), famílias que não se repetem, mods fraturados que não saem e o nível exigido de 80% do maior nível de mod.
4. **Dicas**: melhor custo-benefício, maior chance de item excelente (60% do caminho até o item ideal para a build), qual lado mirar com presságio, chance de acertar cada mod desejado, alertas de Caos em item bom e de nível exigido acima do personagem.

Limitações: a GGG não publica a chance real de cada mod no PoE2 (os arquivos só dizem se o mod pode cair). O Oráculo usa pesos estimados (os 3 melhores tiers de cada família valem 25%, 50% e 75% dos demais), marcados como estimativa na tela. Preços das moedas são uma tabela aproximada (`craft::default_craft_rates`).

Testes: `cargo test` cobre tradução, regras e chances; `cargo test -- --include-ignored` também lê os itens de `fixtures/items/` no PoB. `cd poc && node craft-demo.mjs ../fixtures/items/boots-advanced.txt` mostra a análise do engine no terminal.

## Waystones, busca do vendedor e alertas

**Waystone no Alt+D.** Com o mouse sobre uma waystone, o mesmo Alt+D mostra se a build importada aguenta o mapa: cada mod ganha uma marca (não aguenta, perigoso, atenção, leve, bom) e o motivo ("monstros causam dano extra de frio e sua resistência a frio está 65% abaixo do teto"). O PoB devolve o que a build usa (`build_profile` no `engine/bridge.lua`: resistências e folga acima do teto, recuperação, tipo de dano, crítico, efeitos, maldições, armadura/evasão) e as regras de `app/src-tauri/src/waystone.rs` comparam por palavras, não por texto exato, então tiers e valores novos continuam funcionando. Mod que nenhuma regra conhece aparece sem marca. Sem build importada, as marcas são gerais. O painel também traz uma busca pronta para o baú ou o dispositivo de mapas que acende as waystones sem nenhum mod grave ou perigoso para a build; os mods vêm da lista de stats do trade, então seguem a liga atual.

**Busca do vendedor (Alt+R).** Com a janela do vendedor aberta, Alt+R copia um texto de busca que acende os itens que a build quer: nível das habilidades da skill principal, dano do tipo principal, velocidade de movimento, resistências que faltam (a maior primeiro), vida ou escudo, atributos que faltam, crítico e velocidade de ataque ou conjuração. Nenhuma janela abre; é só colar com Ctrl+V. Para cada stat o app escolhe o menor pedaço do texto que nenhum outro stat tem (`vendor.rs`), no idioma do jogo (aprendido no último item lido) e dentro do limite de 250 letras da caixa de busca. O texto e cada pedaço aparecem na aba "Oráculo de itens".

**Alertas de upgrade barato.** Desligados por padrão (Ajustes do Oráculo). Ligados, o app repete devagar a busca de "Buscar upgrades" (uma busca e um fetch por espaço, 20 s entre espaços, a cada 5 a 60 min) e guarda os anúncios que ganham pelo menos o "ganho mínimo" e custam até o "pagar no máximo". O aviso é uma linha discreta no topo do painel do item e da aba do Oráculo, e o ícone do app pisca na barra de tarefas; nenhuma janela abre sobre o jogo. A vigia pausa 30 s depois de cada Alt+D, espera a "Buscar upgrades" terminar e, se o trade pedir uma pausa, só volta na rodada seguinte (`alerts.rs`).

Testes: `cargo test waystone vendor alerts profile` (o `profile_from_pob` precisa do LuaJIT e roda com `--include-ignored`).

## Oportunidades (lucro com revenda)

A aba "Oportunidades" procura no trade itens que dá para comprar e revender com lucro. O app só lê os anúncios públicos, no ritmo que o site permite, e mostra o que achou. Comprar é sempre uma ação do jogador: o botão "Copiar compra" põe a mensagem do vendedor na área de transferência para colar no chat do jogo, e "trade" abre o anúncio no site. Nada é comprado, sussurrado ou clicado sozinho.

Tipos de oportunidade (`app/src-tauri/src/flip.rs`):

1. **Comprar barato**: item em quantidade (essências, presságios, catalisadores, núcleos de alma...) anunciado no trade abaixo do preço da Casa de Câmbio do jogo. Compra no trade, vende na Casa de Câmbio.
2. **Vender caro**: alguém no trade paga mais por um item do que ele custa na Casa de Câmbio.
3. **Entre jogadores**: um vende abaixo do que outro paga, os dois no trade. Não precisa de preço de referência, então funciona desde os primeiros minutos de uma liga nova.
4. **Únicos**: o anúncio mais barato bem abaixo dos seguintes e do poe.ninja (sem corrompidos).

Como funciona:

- Preço de referência: o snapshot do poe.ninja (`prices.rs`), só com linhas que tiveram volume. Sem ele (começo de liga), divine e chaos vêm do resumo por hora da Casa de Câmbio que a GGG publica em `web.poecdn.com/api/currency-exchange/poe2` e, para itens com 5 ou mais anúncios, a referência é a mediana dos anúncios (marcada como estimativa).
- Busca em massa: `POST /api/trade2/exchange/poe2/<liga>` com `have`/`want`. Para cada item são duas buscas (quem vende e quem compra). O limite dessa rota sem login é 5 a cada 15 s, 10 a cada 90 s e 30 a cada 5 min, então uma rodada confere uns 15 itens a cada 5 minutos. Únicos usam a busca normal e o fetch, que têm limites próprios e rodam em paralelo.
- Lucro: venda na Casa de Câmbio com 5% de folga (taxa e variação). Quantidade limitada pelo estoque, por lotes inteiros e pelo "Gastar no máximo". Avisos quando o vendedor está ausente ou offline e quando o preço está tão baixo que pode ser isca.
- Em 5 de dezembro de 2026 o trade não tinha anúncio de moeda por moeda (Divine por Exalted) na liga atual: isso é negociado na Casa de Câmbio do jogo. Itens em quantidade aparecem, mas com poucos anúncios, e é aí que surgem os preços errados.

Testes: `cargo test flip` (fixtures `trade2-exchange-sellers.json`, copiado de uma resposta real, e `cx-digest-poe2.json`).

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
