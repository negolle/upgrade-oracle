# Como o Path of Exile 2 funciona (referência para o Upgrade Oracle)

Resumo da pesquisa feita em dezembro de 2026 (liga Forbidden Rites, patch 0.5, Path of Building PoE2 0.23.1). Serve para conferir se o app calcula as coisas do jeito que o jogo faz. Onde o número vem do próprio PoB, o arquivo está indicado; onde vem de guia ou fórum, a fonte está no fim.

O app não reimplementa as contas do jogo: quem calcula DPS, vida, resistências e vida efetiva é o Path of Building rodando escondido. Por isso o mais importante é **o cenário que o PoB usa** (seção 1). Um cenário errado deixa todos os números errados, mesmo com a conta certa.

## 1. O cenário do cálculo (aba Configuration do PoB)

O PoB calcula tudo contra um "inimigo" e com uma "penalidade de resistência" escolhidos na aba Configuration. Quando a build não mexe nesses campos, o PoB usa valores de fim de jogo:

| Campo | Padrão do PoB | O que o jogo faz |
|---|---|---|
| Penalidade de resistência elemental | -60% ("Endgame") | 0% no Ato 1 e cresce 10% por vez ao longo da campanha (por nível de área, perto do fim de cada ato), chegando a -60% nos mapas. Caos não tem penalidade. |
| Inimigo | Chefe pináculo nível 82 (armadura ~8.000, evasão ~1.175, golpes de ~965) | Na campanha, os monstros têm mais ou menos o nível do personagem. |

O arquivo da build não guarda campos deixados no padrão, então não dá para saber se o jogador escolheu -60% ou só não mexeu. O importador de personagem do próprio PoB tenta escolher a penalidade pelo ato, mas compara o ato (texto "Act 1") com números e sempre cai em -60% (`src/Classes/ImportTab.lua`, linha ~992). Foi isso que deixou a Huntress nível 4 com Fogo -60%, Frio -41% e Raio -53%, e DPS 4 (ela só acertava 29% dos golpes no chefe nível 82).

**O que o app faz agora** (`engine/bridge.lua`, `applyProgressDefaults`): se o personagem ainda está na campanha pelo nível (tabela de atos do PoB, `build.acts`), e esses campos estão no padrão, o app usa a penalidade do ato (Ato 1: 0%, Ato 2: -10% ... Ato 6: -50%) e um monstro comum do nível do personagem. No fim de jogo fica tudo como o PoB. O que o jogador escolheu no PoB é mantido. O cabeçalho da build mostra o cenário usado.

Faixas de nível por ato no PoB 0.23 (área onde cada ato começa): Ato 2 a partir do 13, Ato 3 do 29, Ato 4 do 45, Ato 5 (interlúdios) do 52, fim de jogo a partir do 65. O jogo aplica a penalidade pelo **nível da área**, não pelo nível do personagem; o app usa o nível do personagem como aproximação. Para mapas (waystones), o app sempre considera -60%.

## 2. Resistências

- Teto padrão: 75% para fogo, frio, raio e caos. Mods de "+% máximo" sobem até 90%.
- Piso: -200% (PoB, `data.misc.ResistFloor`).
- Penalidade da campanha: só elementais, até -60% nos mapas. Recompensas de missão devolvem até +20% (Beira +10% frio no Ato 1, Blackjaw +10% fogo no Ato 3, escolhas do Salão dos Mortos).
- Dano recebido de um tipo = dano × (1 − resistência). Com resistência negativa, o dano aumenta (-17% = 17% a mais).
- Penetração não leva a resistência do alvo abaixo de 0%. Exposição e maldições (Fraqueza Elemental) tiram resistência do total sem teto.
- Para estar no teto depois de -60%, o personagem precisa de ~135% de resistência bruta.
- No PoB: `FireResist` já vem limitado ao teto; `FireResistOverCap` é o que passa; `MissingFireResist` é o que falta. O teto da build é `FireResist + MissingFireResist`.

## 3. Dano e DPS

- "Increased" e "reduced" somam entre si; "more" e "less" multiplicam.
- Acerto: chance = 1,25 × precisão ÷ (precisão + 0,3 × evasão do alvo), entre 5% e 100% (`CalcDefence.lua`, `calcs.hitChance`). Por isso um personagem fraco contra um chefe nível 82 quase não acerta.
- Crítico: bônus base de 100% (o golpe crítico dá 200%).
- Armadura do inimigo reduz dano físico como abaixo, até 75% para monstros.
- O PoB mostra `FullDPS` (soma das habilidades marcadas "Include in Full DPS") e `CombinedDPS` (a habilidade principal, com ailments). Se nenhuma habilidade está marcada, `FullDPS` é 0. O app usa `FullDPS` quando é maior que zero e `CombinedDPS` nos outros casos, inclusive na busca do trade.

## 4. Defesas e vida efetiva

- Armadura: redução física = armadura ÷ (armadura + 10 × dano do golpe), até 90% (`data.misc.ArmourRatio = 10`). Funciona melhor contra muitos golpes pequenos.
- Evasão: chance de evitar golpes (ataques e, desde 0.3, magias), até 95%, sem sequências de sorte.
- Deflexão: parte da evasão vira "deflection rating"; quando deflete, o golpe causa 40% menos.
- Escudo de energia: absorve antes da vida; dano de caos tira o dobro do escudo; recarrega 4 s depois do último golpe.
- Vida efetiva (`TotalEHP` do PoB) é quanto dano o personagem aguenta antes de morrer, contra os golpes do inimigo da configuração. Depende muito do inimigo: contra um chefe pináculo, um personagem nível 4 fica com vida efetiva menor que vida + escudo.
- Atributos: cada ponto de Força dá +2 de vida, Destreza +6 de precisão, Inteligência +2 de mana (`CalcPerform.lua`). Item ou gema cujo requisito de atributo não é cumprido para de funcionar no jogo, mas o PoB continua somando: o app avisa.

## 5. Itens e mods

- Mágico: até 1 prefixo e 1 sufixo. Raro: até 3 prefixos e 3 sufixos.
- Cada mod tem um nível mínimo; o item só pode ganhar mods até o nível do item.
- Nível exigido do item ≈ 80% do maior nível de mod que ele tem (ou o nível da base, o que for maior).
- Mods da mesma família não se repetem no item.
- Runas e encantamentos aparecem no texto do PoB contados junto com as implícitas ("Implicits: N"), mas não são implícitas.

## 6. Craft

- Transmutação: normal → mágico com 1 mod. Aumento: adiciona 1 mod a um mágico. Régio: mágico → raro com +1 mod. Exaltado: +1 mod num raro. Caos: tira 1 mod aleatório e põe outro. Anulação: tira 1 mod. Divino: rerrola os valores.
- Versões Maior e Perfeita põem mods de nível mínimo: Exaltado, Régio e Caos 35/50; Transmutação e Aumento 44/70 (poe2db, texto do item).
- Essências: as normais e Maiores fazem mágico → raro com um mod garantido; as Perfeitas trocam um mod aleatório de um raro pelo mod garantido.
- Presságios (omens): Exaltação Sinistra/Destra (exaltado só prefixo/sufixo), Exaltação Maior (dois mods), Anulação Sinistra/Destra, Erosão (Erasure) Sinistra/Destra para o Caos, Desbaste (Whittling: o Caos tira o mod de menor nível). Cada lado tem preço próprio.
- A GGG não publica a chance de cada mod no PoE2; o app usa pesos estimados.

## 7. Trade e preços

- A busca sem login não aceita a soma ponderada do PoB ("Query is too complex"); o app troca por uma busca de "pelo menos 3 de 8 mods".
- Filtro de preço sem moeda escolhida = "equivalente em Exaltado".
- Limites de busca vêm nos cabeçalhos `X-Rate-Limit-*` (janelas de 10 s, 60 s, 5 min e 6 h); passar deles dá 429 e bloqueio.
- Cotação em 6/12/2026 (poe.ninja, Forbidden Rites): 1 divino ≈ 383 exaltados, 1 caos ≈ 31 ex, 1 anulação ≈ 209 ex, 1 régio ≈ 1,8 ex, 1 alquimia ≈ 2,7 ex. A tabela de reserva do app (`analysis::default_rates`, `craft::default_craft_rates`) usa esses valores quando o poe.ninja não carrega.

## Fontes

- Path of Building PoE2 0.23.1: `src/Modules/ConfigOptions.lua`, `CalcSetup.lua`, `CalcDefence.lua`, `CalcPerform.lua`, `Data.lua`, `Classes/ImportTab.lua`, `Classes/Item.lua`.
- [Mobalytics: Resistances](https://mobalytics.gg/poe-2/guides/resistances), [Attributes](https://mobalytics.gg/poe-2/guides/attributes), [Mechanics](https://mobalytics.gg/poe-2/guides/mechanics), [Deflection](https://mobalytics.gg/poe-2/guides/deflection), [0.3 crafting changes](https://mobalytics.gg/poe-2/guides/0-3-crafting-changes).
- [Fórum oficial: resistance bug .4f](https://www.pathofexile.com/forum/view-thread/3913364) (penalidade por nível de área: 54, 60 e 65), [Trying to understand the game](https://www.pathofexile.com/forum/view-thread/3775231).
- [PoE2 Resistances & Defenses cheatsheet (0.5.2)](https://novatus9.github.io/poe2-cheatsheets/resistances/).
- [poe2db: Greater Orb of Transmutation](https://poe2db.tw/us/Greater_Orb_of_Transmutation) (nível mínimo 44).
- [timesaver.gg: Greater and Perfect currency](https://timesaver.gg/blog/poe2-greater-perfect-currency-guide).
- [Vulkk: patch 0.5.0](https://vulkk.com/2026/05/22/path-of-exile-2-patch-0-5-0-changes-overview/).
- poe.ninja, pelo arquivo de preços do próprio app (branch `prices`, `poe2/forbiddenrites.json`).
