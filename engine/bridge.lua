-- Upgrade Oracle engine bridge.
-- Loads Path of Building (PoE2) headless and answers JSON requests, one per line on stdin.
-- Each response is one JSON line on stdout. Everything PoB prints goes to stderr.
--
-- Run from PoB's src/ directory:
--   luajit /path/to/engine/bridge.lua
-- with LUA_PATH pointing at ../runtime/lua (see engine/run-engine.sh).

local stdout = io.stdout
local function log(...)
	local parts = {}
	for i = 1, select("#", ...) do parts[#parts + 1] = tostring(select(i, ...)) end
	io.stderr:write(table.concat(parts, "\t"), "\n")
end
-- PoB talks a lot through print/ConPrintf; keep stdout clean for the protocol.
print = log

-- If PoB fails to start, HeadlessWrapper prints the error and waits on io.read for a key
-- press, which would hang us (stdin is our request pipe). Make that read return at once.
local realRead = io.read
io.read = function() return nil end
dofile("HeadlessWrapper.lua")
io.read = realRead
function ConPrintf(fmt, ...) log(string.format(fmt, ...)) end

if not build or (__mainObject__ and __mainObject__.promptMsg) then
	stdout:write(require("dkjson").encode({ error = "PoB failed to start: " .. tostring(__mainObject__ and __mainObject__.promptMsg) }), "\n")
	stdout:flush()
	os.exit(1)
end

local json = require("dkjson")

-- Stats we report. Values come straight from PoB's main output.
local STAT_KEYS = {
	"FullDPS", "TotalDPS", "CombinedDPS", "TotalDot", "Life", "EnergyShield", "Mana", "Spirit",
	"TotalEHP", "Armour", "Evasion",
	"FireResist", "ColdResist", "LightningResist", "ChaosResist",
	"FireResistOverCap", "ColdResistOverCap", "LightningResistOverCap", "ChaosResistOverCap",
	"MissingFireResist", "MissingColdResist", "MissingLightningResist", "MissingChaosResist",
	"Str", "Dex", "Int", "ReqStr", "ReqDex", "ReqInt", "MovementSpeedMod", "EffectiveMovementSpeedMod",
}

local function pickStats(output)
	local out = {}
	for _, k in ipairs(STAT_KEYS) do
		local v = output[k]
		if type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge then
			out[k] = v
		end
	end
	return out
end

local function diffStats(base, new)
	local d = {}
	for k, v in pairs(new) do
		local b = base[k]
		if b and v ~= b then d[k] = v - b end
	end
	return d
end

local function currentStats()
	return pickStats(build.calcsTab.mainOutput)
end

local function equippedItems()
	local list = {}
	for _, slot in ipairs(build.itemsTab.orderedSlots) do
		local item = slot.selItemId and build.itemsTab.items[slot.selItemId]
		if item and not slot.inactive then
			list[#list + 1] = {
				slot = slot.slotName,
				name = item.name,
				base = item.baseName,
				type = item.type,
				rarity = item.rarity,
				raw = item:BuildRaw(),
			}
		end
	end
	return list
end

-- Bases de referência para procurar um item que o PoB aceite na mão secundária vazia.
local function emptyOffhandBase()
	for _, name in ipairs({ "Broadhead Quiver", "Splintered Tower Shield", "Twig Focus", "Rattling Sceptre" }) do
		local base = data.itemBases[name]
		if base and build.itemsTab:IsItemValidForSlot({ base = base, type = base.type, rarity = "RARE" }, "Weapon 2") then
			return name
		end
	end
end

local function mainSkillName()
	local ms = build.calcsTab.mainEnv and build.calcsTab.mainEnv.player and build.calcsTab.mainEnv.player.mainSkill
	return ms and ms.activeEffect and ms.activeEffect.grantedEffect and ms.activeEffect.grantedEffect.name or nil
end

-- The character's level. Builds in PoB's "Auto" level mode keep a stale level in the file
-- (often 1) until the GUI estimates it from the passive points, so estimate it here too.
-- nil when unknown, so no level filter is applied.
local function characterLevel()
	if build.characterLevelAutoMode then
		local ok, err = pcall(function() build:EstimatePlayerProgress() end)
		if not ok then log("level estimate failed: " .. tostring(err)) end
	end
	local level = tonumber(build.characterLevel)
	return level and level > 1 and level or nil
end


-- Where the character is in the game, for the two settings PoB leaves at endgame values
-- unless the player changes them in the Configuration tab:
--   * Elemental resistance penalty: PoB's default is -60% ("Endgame"). In PoE2 the penalty
--     grows by 10% as the campaign goes (0% in act 1, -60% in maps), so a level 4 character
--     showed -60% fire resistance it does not have in the game.
--   * The enemy: PoB's default is a Guardian/Pinnacle boss of level 82 (armour 8000+,
--     evasion 1175, hits of 965). A level 4 character hit it 29% of the time and showed 4 DPS,
--     and its effective life was measured against boss hits.
-- PoB's own account import tries to set the penalty by act, but compares the act ("Act 1",
-- a string) to numbers, so it always falls back to -60%. The XML does not keep settings left
-- at their default, so a setting still at its default is taken as "not chosen": for a
-- character still in the campaign it becomes the act's penalty and a normal monster of the
-- character's level. Anything the player picked in PoB is kept.
local DEFAULT_PENALTY, DEFAULT_ENEMY = -60, "Pinnacle"

-- The act of a character of this level, the way PoB estimates it from its quest table
-- (build.acts: the area level where each act starts). Returns act, lastAct.
local function campaignAct(level)
	local acts = build.acts or {}
	local last = #acts
	if last == 0 or not level then return nil, last end
	local act = 1
	while act < last and level > acts[act + 1].level do act = act + 1 end
	return act, last
end

local function nextResistancePenalty(current)
	local act, last = campaignAct(tonumber(build.characterLevel))
	if act and act < last and current > DEFAULT_PENALTY then
		return math.max(DEFAULT_PENALTY, current - 10)
	end
end

-- The resistance penalty of an act, as in PoB's list: act 1 0%, act 2 -10% ... endgame -60%.
local function actPenalty(act, last)
	if not act or act >= last then return -60 end
	return math.max(-50, (1 - act) * 10) -- not -10 * 0, which is -0
end

local function applyProgressDefaults()
	local input = build.configTab.input
	characterLevel() -- estimates the level of builds in "Auto" mode
	local act, last = campaignAct(tonumber(build.characterLevel))
	local info = {
		act = act and (act >= last and "endgame" or act) or nil,
		resistancePenalty = input.resistancePenalty or DEFAULT_PENALTY,
		enemy = input.enemyIsBoss or DEFAULT_ENEMY,
		adjusted = {},
	}
	if not act or act >= last then return info end
	local changed = false
	if (input.resistancePenalty or DEFAULT_PENALTY) == DEFAULT_PENALTY then
		input.resistancePenalty = actPenalty(act, last)
		info.resistancePenalty = input.resistancePenalty
		table.insert(info.adjusted, "resistancePenalty")
		changed = true
	end
	if (input.enemyIsBoss or DEFAULT_ENEMY) == DEFAULT_ENEMY then
		input.enemyIsBoss = "None"
		info.enemy = "None"
		table.insert(info.adjusted, "enemy")
		changed = true
	end
	if changed then
		build.configTab:BuildModList()
		build.buildFlag = true
		runCallback("OnFrame")
	end
	info.enemyLevel = build.configTab.enemyLevel
	return info
end

local handlers = {}

function handlers.ping() return { pong = true } end

-- params: { xml = "<PathOfBuilding2>...</PathOfBuilding2>" }
function handlers.load_build(p)
	assert(type(p.xml) == "string", "xml is required")
	loadBuildFromXML(p.xml, p.name or "imported")
	local assumptions = applyProgressDefaults()
	assumptions.nextResistancePenalty = nextResistancePenalty(assumptions.resistancePenalty)
	return {
		className = build.spec and build.spec.curClassName,
		ascendancy = build.spec and build.spec.curAscendClassName,
		level = characterLevel() or build.characterLevel,
		assumptions = assumptions,
		mainSkill = mainSkillName(),
		stats = currentStats(),
		items = equippedItems(),
		canSearchOffhand = not not (build.itemsTab.items[build.itemsTab.slots["Weapon 2"].selItemId] or emptyOffhandBase()),
	}
end


-- What the build relies on, for judging waystone mods and writing vendor searches.
-- returns: numbers from PoB's output plus the main skill's types and damage split.
local PROFILE_KEYS = {
	"Life", "EnergyShield", "Mana", "Armour", "Evasion", "Str", "Dex", "Int", "ReqStr", "ReqDex", "ReqInt",
	"FireResist", "ColdResist", "LightningResist", "ChaosResist",
	"FireResistOverCap", "ColdResistOverCap", "LightningResistOverCap", "ChaosResistOverCap",
	"MissingFireResist", "MissingColdResist", "MissingLightningResist", "MissingChaosResist",
	"CritChance", "HitChance", "Speed", "CombinedDPS", "FullDPS", "TotalDot",
	"IgniteDPS", "PoisonDPS", "BleedDPS", "LifeRegenRecovery", "LifeLeechGainRate", "EnergyShieldRecharge",
	"ManaRegenRecovery", "ManaPerSecondCost", "ManaLeechGainRate", "ManaOnHitRate", "MovementSpeedMod", "TotalEHP",
	-- roubo puro (sem "ganho por acerto"), para julgar mods "cannot leech"
	"LifeLeechRate", "ManaLeechRate", "EnergyShieldLeechRate",
}
function handlers.build_profile()
	local o = build.calcsTab.mainOutput
	local stats = {}
	for _, k in ipairs(PROFILE_KEYS) do
		local v = o[k]
		if type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge then stats[k] = v end
	end
	local env = build.calcsTab.mainEnv
	local ms = env and env.player and env.player.mainSkill
	local names = {}
	for n, id in pairs(SkillType or {}) do names[id] = n end
	local types = {}
	for id in pairs(ms and ms.skillTypes or {}) do
		if names[id] then types[#types + 1] = names[id] end
	end
	table.sort(types)
	-- Average hit by damage type: attacks keep it per hand, spells on the output itself.
	local damage = {}
	local src = o.MainHand or o
	for _, t in ipairs({ "Physical", "Fire", "Cold", "Lightning", "Chaos" }) do
		local lo, hi = src[t .. "StoredHitMin"] or src[t .. "Min"], src[t .. "StoredHitMax"] or src[t .. "Max"]
		if type(lo) == "number" and type(hi) == "number" then damage[t] = (lo + hi) / 2 end
	end
	local curses = false
	for _, skill in ipairs(env and env.player and env.player.activeSkillList or {}) do
		if skill.skillTypes and skill.skillTypes[SkillType.AppliesCurse] then curses = true end
	end
	return {
		className = build.spec and build.spec.curClassName,
		level = build.characterLevel,
		mainSkill = mainSkillName(),
		skillTypes = types,
		damage = damage,
		usesCurses = curses,
		stats = stats,
		resistancePenalty = build.configTab.input.resistancePenalty,
	}
end

function handlers.socket_groups()
	local groups = {}
	for i, g in ipairs(build.skillsTab.socketGroupList) do
		groups[i] = g.displayLabel or g.label or ""
	end
	return { groups = groups }
end

function handlers.stats() return { stats = currentStats() } end
function handlers.items() return { items = equippedItems() } end

-- Export the current build as PoB XML (used to make fixtures).
function handlers.save_xml() return { xml = build:SaveDB("export") } end

-- Paste helpers, mainly for building test fixtures without the GUI.
function handlers.new_build() newBuild(); return { ok = true } end
function handlers.equip_raw(p)
	build.itemsTab:CreateDisplayItemFromRaw(p.text)
	assert(build.itemsTab.displayItem, "PoB could not read this item")
	build.itemsTab:AddDisplayItem()
	runCallback("OnFrame")
	return { stats = currentStats() }
end
function handlers.add_skill(p)
	build.skillsTab:PasteSocketGroup(p.text)
	runCallback("OnFrame")
	return { mainSkill = mainSkillName(), stats = currentStats() }
end
-- Select the main skill by socket group index (1-based, as in the Skills tab).
function handlers.set_main_group(p)
	build.mainSocketGroup = p.index
	build.buildFlag = true
	runCallback("OnFrame")
	return { mainSkill = mainSkillName(), stats = currentStats() }
end
-- Extra mods typed in the Configuration tab ("Custom modifiers").
function handlers.set_custom_mods(p)
	build.configTab.input.customMods = p.text
	build.configTab:BuildModList()
	build.buildFlag = true
	runCallback("OnFrame")
	return { stats = currentStats() }
end
-- The enemy the numbers are calculated against (a preset: normal monsters for the campaign and
-- maps, the pinnacle boss for bossing). params: { enemy = "None"|"Boss"|"Pinnacle"|"Uber" }
function handlers.set_enemy(p)
	local allowed = { None = true, Boss = true, Pinnacle = true, Uber = true }
	assert(allowed[p.enemy], "unknown enemy " .. tostring(p.enemy))
	build.configTab.input.enemyIsBoss = p.enemy
	-- Normal monsters don't use a boss's slam: a boss skill set in the build would keep its
	-- damage and penetration on top of the "normal monsters" focus.
	if p.enemy == "None" then
		build.configTab.input.presetBossSkills = "None"
	end
	build.configTab:BuildModList()
	build.buildFlag = true
	runCallback("OnFrame")
	return { enemy = p.enemy, enemyLevel = build.configTab.enemyLevel, stats = currentStats() }
end
function handlers.set_level(p)
	build.characterLevel = p.level
	build.characterLevelAutoMode = false
	build.configTab:BuildModList()
	build.buildFlag = true
	runCallback("OnFrame")
	return { stats = currentStats() }
end

-- Mod lines PoB could not read: their effect is missing from the simulation, so the gain
-- shown for that item is a lower bound. Returns the lines themselves.
function unsupportedLines(item)
	local out = {}
	for _, list in ipairs({ item.enchantModLines, item.runeModLines, item.implicitModLines, item.explicitModLines }) do
		for _, modLine in ipairs(list or {}) do
			if modLine.extra and not modLine.custom then out[#out + 1] = modLine.line end
		end
	end
	return out
end

-- Estima os atributos que o item precisa fornecer para as outras peças e gemas.
-- A simulação da troca confere os requisitos com todos os mods do novo item.
function handlers.slot_needs(p)
	assert(build.itemsTab.slots[p.slot], "unknown slot " .. tostring(p.slot))
	local need = { Str = 0, Dex = 0, Int = 0 }
	local calcFunc = build.calcsTab:GetMiscCalculator()
	-- O CalcSetup usa nil como substituto, removendo também os requisitos da base antiga.
	local o = calcFunc({ repSlotName = p.slot })
	for _, a in ipairs({ "Str", "Dex", "Int" }) do
		local have, req = tonumber(o[a]) or 0, tonumber(o["Req" .. a]) or 0
		if req > have then need[a] = math.ceil(req - have) end
	end
	return need
end

-- Simulate several swaps at once (a whole purchase): each item goes into its slot together,
-- so stacking multipliers and shared caps (two items both giving resistance over the cap) come
-- out as in the game instead of adding single-swap gains. The build is put back afterwards.
-- params: { swaps = { { slot = "Boots", item = "Rarity: RARE\n..." }, ... } }
function handlers.compare_set(p)
	assert(type(p.swaps) == "table" and #p.swaps > 0, "swaps is required")
	local level = characterLevel() or tonumber(build.characterLevel)
	local _, baseOutput = build.calcsTab:GetMiscCalculator()
	local base = pickStats(baseOutput)
	local itemsTab = build.itemsTab
	local added, previous, names = {}, {}, {}
	local levelBlockedSlots = {}
	-- A skill granted by an item (an amulet's Lightning Bolt) loses its group while that item is
	-- out, and PoB makes a new group, at the end of the list, when it comes back: the main
	-- skill would then point at another group. Remember it to find it again.
	-- The Calcs tab keeps its own selected group, which moves the same way.
	local groups = build.skillsTab.socketGroupList
	local mainGroup = groups[build.mainSocketGroup]
	local calcsGroup = groups[build.calcsTab.input.skill_number]
	-- Same key the vendor uses for granted groups (CalcSetup getGrantedSkillGroupKey): origin,
	-- slot and the first gem's skillId. A group the user made (no source) falls back to the label.
	local function keyOf(g)
		if not g then return nil end
		if g.source then
			local first = g.gemList and g.gemList[1]
			return (g.source or "") .. "\0" .. (g.slot or "") .. "\0" .. ((first and first.skillId) or "")
		end
		return g.label
	end
	local mainActive = mainGroup and mainGroup.mainActiveSkill
	local function findAgain(group)
		if not group then return nil end
		local list = build.skillsTab.socketGroupList
		for i, g in ipairs(list) do
			if g == group then return i, g end
		end
		local key = keyOf(group)
		if not key then return nil end
		for i, g in ipairs(list) do
			if keyOf(g) == key then return i, g end
		end
	end
	local ok, err = pcall(function()
		for i, s in ipairs(p.swaps) do
			local slot = itemsTab.slots[s.slot]
			assert(slot, "unknown slot " .. tostring(s.slot))
			local item = new("Item"):Item(s.item)
			if not item.base then error("PoB could not read item " .. i) end
			if level and (item.requirements.level or 0) > level then
				table.insert(levelBlockedSlots, s.slot)
			end
			itemsTab:AddItem(item, true)
			added[#added + 1] = item
			previous[#previous + 1] = { slot = slot, id = slot.selItemId }
			slot:SetSelItemId(item.id)
			names[i] = item.name
		end
		build.buildFlag = true
		runCallback("OnFrame")
	end)
	local stats
	if ok then
		local _, output = build.calcsTab:GetMiscCalculator()
		stats = pickStats(output)
	end
	-- Put the build back as it was, whatever happened.
	for i = #previous, 1, -1 do
		previous[i].slot:SetSelItemId(previous[i].id or 0)
	end
	for _, item in ipairs(added) do
		itemsTab:DeleteItem(item, true)
	end
	build.buildFlag = true
	runCallback("OnFrame")
	local mainAt, mainNow = findAgain(mainGroup)
	local calcsAt = findAgain(calcsGroup)
	local moved = false
	if mainAt and mainAt ~= build.mainSocketGroup then
		build.mainSocketGroup = mainAt
		moved = true
	end
	if mainNow and mainNow ~= mainGroup and mainActive and mainNow.mainActiveSkill ~= mainActive then
		mainNow.mainActiveSkill = mainActive
		moved = true
	end
	if calcsAt and calcsAt ~= build.calcsTab.input.skill_number then
		build.calcsTab.input.skill_number = calcsAt
		moved = true
	end
	if moved then
		build.buildFlag = true
		runCallback("OnFrame")
	end
	assert(ok, err)
	return { base = base, stats = stats, diff = diffStats(base, stats), names = names, levelBlockedSlots = levelBlockedSlots }
end

local function calculateItem(calcFunc, slot, text, useFullDPS)
	local item = new("Item"):Item(text)
	if not item.base then error("PoB could not read this item") end
	local output = calcFunc({ repSlotName = slot, repItem = item }, useFullDPS)
	return pickStats(output), item
end

-- Simulate swapping one or more candidate items into a slot without changing the build.
-- params: { slot = "Boots", items = { "Rarity: RARE\n...", ... } }
-- returns: { base = stats, results = [ { ok, name, stats, diff, requirements, error } ] }
function handlers.compare(p)
	assert(type(p.slot) == "string", "slot is required")
	assert(build.itemsTab.slots[p.slot], "unknown slot " .. p.slot)
	local calcFunc, baseOutput = build.calcsTab:GetMiscCalculator()
	local base = pickStats(baseOutput)
	local results = {}
	for i, text in ipairs(p.items or {}) do
		local ok, res = pcall(function()
			local stats, item = calculateItem(calcFunc, p.slot, text)
			local req = item.requirements
			local function whole(v) return math.floor((tonumber(v) or 0) + 0.5) end
			local requirements = { level = whole(req.level), str = whole(req.strMod or req.str), dex = whole(req.dexMod or req.dex), int = whole(req.intMod or req.int) }
			return { ok = true, name = item.name, stats = stats, diff = diffStats(base, stats), requirements = requirements, unsupported = unsupportedLines(item) }
		end)
		results[i] = ok and res or { ok = false, error = tostring(res) }
	end
	return { base = base, results = results }
end

-- Each swap is independent, measured against the equipped build at the next penalty.
function handlers.compare_next_milestone(p)
	local input = build.configTab.input
	local previous = input.resistancePenalty
	local penalty = nextResistancePenalty(previous or DEFAULT_PENALTY)
	assert(penalty, "a build não tem próximo marco de resistência")
	local function rebuild()
		-- OnFrame clears PoB's caches and regenerates the misc calculator.
		build.buildFlag = true
		runCallback("OnFrame")
	end
	local ok, result = pcall(function()
		input.resistancePenalty = penalty
		rebuild()
		local calcFunc, baseOutput = build.calcsTab:GetMiscCalculator()
		local base = pickStats(baseOutput)
		local results = {}
		for i, swap in ipairs(p.swaps) do
			local success, stats = pcall(function()
				assert(build.itemsTab.slots[swap.slot], "unknown slot " .. tostring(swap.slot))
				return calculateItem(calcFunc, swap.slot, swap.item, false)
			end)
			results[i] = success and stats or json.null
		end
		return { base = base, results = results }
	end)
	input.resistancePenalty = previous
	-- Unlike enemy settings, this input is read directly by CalcSetup, without BuildModList.
	rebuild()
	assert(ok, result)
	return result
end

-- Build a weighted-sum trade2 search for one slot using PoB's own Trader query generator.
-- PoB tests every possible mod for that slot against the build and weights them by
-- how much they improve the chosen stats (default: DPS x1, EHP x0.5, or dpsWeight/ehpWeight).
-- params: { slot = "Boots", statWeights = [{stat, weightMult}], maxPrice, maxPriceType, maxLevel (default: the build's level),
--           tradeType = "securable"|"available"|"online"|..., includeCorrupted, includeRunes }
-- returns: { query = <trade2 search body "query" object>, error }
-- The DPS the app shows and scores: Full DPS when some skill is in it, else the main skill's.
-- PoB's generator only falls back from FullDPS when the stat is missing, but builds with no
-- skill marked "Include in Full DPS" have FullDPS = 0, so every damage mod weighed 0 and
-- the search only looked for defences.
local function dpsStat(output)
	return (tonumber(output.FullDPS) or 0) > 0 and "FullDPS" or "CombinedDPS"
end
local function defaultStatWeights(dpsWeight, ehpWeight)
	local weights = {}
	local dw, ew = tonumber(dpsWeight) or 1.0, tonumber(ehpWeight) or 0.5
	if dw > 0 then table.insert(weights, { stat = dpsStat(build.calcsTab.mainOutput), weightMult = dw }) end
	if ew > 0 then table.insert(weights, { stat = "TotalEHP", weightMult = ew }) end
	if #weights == 0 then weights = { { stat = dpsStat(build.calcsTab.mainOutput), weightMult = 1.0 } } end
	return weights
end

local queryGen
local function tradeQuery(p, emptyBase)
	local slot = build.itemsTab.slots[p.slot]
	assert(slot, "unknown slot " .. tostring(p.slot))
	queryGen = queryGen or new("TradeQueryGenerator"):TradeQueryGenerator({ itemsTab = build.itemsTab })
	local itemsTab = build.itemsTab
	local equipped = itemsTab.items[slot.selItemId]
	if emptyBase then
		-- O gerador usa a base de referência para escolher a categoria e pesar mods.
		-- A substituição fica só na visão do gerador, sem equipar nada na build.
		local item = new("Item"):Item("Rarity: RARE\nReferência\n" .. emptyBase)
		itemsTab = setmetatable({ items = { [-1] = item } }, { __index = itemsTab })
		slot = setmetatable({ selItemId = -1 }, { __index = slot })
	end
	queryGen.itemsTab = itemsTab
	queryGen.queryTab = { itemsTab = build.itemsTab }
	local tradeTypes = { securable = 1, available = 2, onlineleague = 3, online = 4, any = 5 }
	queryGen.tradeTypeIndex = tradeTypes[p.tradeType or "securable"] or 1
	local result
	queryGen.requesterCallback = function(_, query, errMsg) result = { query = query, error = errMsg } end
	queryGen.requesterContext = {}
	local statWeights = p.statWeights or defaultStatWeights(p.dpsWeight, p.ehpWeight)
	local maxLevel = p.maxLevel or characterLevel()
	queryGen:StartQuery(slot, {
		statWeights = statWeights,
		maxPrice = p.maxPrice,
		maxPriceType = p.maxPriceType,
		includeCorrupted = p.includeCorrupted == true,
		includeRunes = p.includeRunes == true,
		includeMirrored = false,
		-- Only items the character can wear now: required level up to the build's level.
		maxLevel = maxLevel,
	})
	if not queryGen.calcContext.co then
		error("this slot is not supported for trade queries")
	end
	local t0 = os.clock()
	while queryGen.calcContext.co do
		queryGen:OnFrame()
	end
	assert(result, "query generator did not finish")
	result.seconds = os.clock() - t0
	result.maxLevel = maxLevel
	result.statWeights = statWeights
	result.referenceValue = queryGen.calcContext.baseStatValue
	result.equipped = equipped ~= nil
	-- Typical roll of each mod (the generator's mean stat diff over its weight), so a search
	-- without login can ask for values that matter instead of any roll of the mod.
	result.mods = {}
	for _, m in ipairs(queryGen.modWeights or {}) do
		if m.weight and m.weight ~= 0 and m.meanStatDiff then
			table.insert(result.mods, { id = m.tradeModId, weight = m.weight, mean = m.meanStatDiff / m.weight })
		end
	end
	result.filterCount = result.query and #result.query.stats[1].filters or 0
	return result
end

function handlers.trade_query(p) return tradeQuery(p) end

local upgradeQueries = {}
local queryOutput, queryDpsWeight, queryEhpWeight
function handlers.upgrade_trade_query(p)
	local output = build.calcsTab.mainOutput
	if queryOutput ~= output or queryDpsWeight ~= p.dpsWeight or queryEhpWeight ~= p.ehpWeight then
		upgradeQueries = {}
		queryOutput, queryDpsWeight, queryEhpWeight = output, p.dpsWeight, p.ehpWeight
	end
	local cached = upgradeQueries[p.slot]
	if cached then return cached end
	local slot = build.itemsTab.slots[p.slot]
	local emptyBase
	if p.slot == "Weapon 2" and not build.itemsTab.items[slot.selItemId] then
		emptyBase = assert(emptyOffhandBase(), "a build não pode equipar um item neste espaço")
	end
	local result = tradeQuery(p, emptyBase)
	if not result.error then upgradeQueries[p.slot] = result end
	return result
end

local tradeHelpers = LoadModule("Classes/TradeHelpers")
function handlers.slot_strength(p)
	local slot = build.itemsTab.slots[p.slot]
	local item = slot and build.itemsTab.items[slot.selItemId]
	if not item then return {} end
	local result = { itemLevel = item.itemLevel, requiredLevel = item.requirements.naturalLevel }
	local ok, generated = pcall(handlers.upgrade_trade_query, p)
	if not ok or not generated.query then return result end
	-- Compara o item completo e a base de teste com o espaço vazio, na escala dos pesos do PoB.
	local measured, equippedValue, referenceValue = pcall(function()
		local calc, equipped = build.calcsTab:GetMiscCalculator()
		local empty = calc({ repSlotName = p.slot })
		local ratio = queryGen.WeightedRatioOutputs
		local emptyValue = ratio(equipped, empty, generated.statWeights) * 1000
		return ratio(equipped, equipped, generated.statWeights) * 1000 - emptyValue,
			generated.referenceValue - emptyValue
	end)
	if not measured then return result end
	result.equippedValue = equippedValue
	local typical, count, useful = 0, 0, {}
	-- O gerador já ordena por contribuição média. Use até seis rolagens de referência.
	for _, mod in ipairs(generated.mods) do
		local hash = mod.id:match("stat_(%d+)")
		if hash and not useful[hash] then
			useful[hash] = true
			if count < 6 then
				typical = typical + mod.weight * mod.mean
				count = count + 1
			end
		end
	end
	result.typicalValue = referenceValue + typical
	result.usefulMods = 0
	for _, list in ipairs({ item.explicitModLines, item.implicitModLines }) do
		for _, mod in ipairs(list) do
			if item:CheckModLineVariant(mod) then
				for _, hash in ipairs(tradeHelpers.findTradeHash(mod.line)) do
					if useful[tostring(hash)] then
						result.usefulMods = result.usefulMods + 1
						break
					end
				end
			end
		end
	end
	return result
end

-- Convert a trade2 fetch response (the raw JSON text) into PoB item text plus listing info,
-- reusing PoB's own converter. returns: { items = [ { item_string, amount, currency, id, ... } ] }
function handlers.convert_listings(p)
	assert(type(p.json) == "string", "json is required")
	local req = new("TradeQueryRequests"):TradeQueryRequests()
	local out
	req:FetchResultBlock("local", function(items, errMsg) out = { items = items, error = errMsg } end)
	local queue = req.requestQueue["fetch"]
	queue[#queue].callback(p.json)
	return out
end

-- Item crafting analysis lives in craft.lua, next to this file.
do
	-- arg[0] may be a Windows verbatim path ("\\?\D:\...") where "/" is not a separator.
	local script = (arg and arg[0] or ""):gsub("^\\\\%?\\", "")
	local here, sep = script:match("^(.*)([/\\])")
	local craft = dofile(here and (here .. sep .. "craft.lua") or "craft.lua")
	craft.register(handlers)
end

local function respond(id, result, err)
	local msg = { id = id }
	if err then msg.error = err else msg.result = result end
	stdout:write(json.encode(msg), "\n")
	stdout:flush()
end

respond(nil, { ready = true, pobVersion = launch and launch.versionNumber })

for line in io.stdin:lines() do
	if line ~= "" then
		local req, _, decodeErr = json.decode(line)
		if not req then
			respond(nil, nil, "invalid json: " .. tostring(decodeErr))
		else
			local h = handlers[req.method]
			if not h then
				respond(req.id, nil, "unknown method " .. tostring(req.method))
			else
				local ok, res = xpcall(function() return h(req.params or {}) end, debug.traceback)
				if ok then respond(req.id, res) else respond(req.id, nil, res) end
			end
		end
	end
end
