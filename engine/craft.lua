-- Upgrade Oracle: item crafting analysis.
--
-- Reads an item copied from the game (Ctrl+C or the advanced Ctrl+Alt+C), works out which
-- prefix/suffix each mod is, lists every mod that can still roll on the base, and asks PoB how
-- much each one is worth to the loaded build. The crafting odds themselves (Monte Carlo over
-- currencies and omens) are computed by the app from this data.
--
-- Loaded by bridge.lua; registers the `craft_analyze` handler.

local m_floor, m_max, m_min, m_abs = math.floor, math.max, math.min, math.abs
local t_insert, t_sort = table.insert, table.sort

local M = {}

-- ---------------------------------------------------------------------------------------------
-- Text helpers

local NUM = "%-?%d+%.?%d*"

--- Turns a mod line into a template ("+# to maximum Life") plus its numbers.
-- Copied lines look like "+65(60-69) to maximum Life"; PoB's mod data like "+(60-69) to maximum Life".
-- returns template, values (rolled number or nil), ranges ({min,max} or nil)
local function templateOf(line)
	local values, ranges = {}, {}
	local out = {}
	local i = 1
	local s = line
	while i <= #s do
		-- rolled value with its range: 65(60-69)
		local a, b, v, lo, hi = s:find("^(" .. NUM .. ")%((" .. NUM .. ")%-(" .. NUM .. ")%)", i)
		if a then
			out[#out + 1] = "#"
			values[#values + 1] = tonumber(v)
			ranges[#ranges + 1] = { tonumber(lo), tonumber(hi) }
			i = b + 1
		else
			-- bare range from PoB data: (60-69)
			a, b, lo, hi = s:find("^%((" .. NUM .. ")%-(" .. NUM .. ")%)", i)
			if a then
				out[#out + 1] = "#"
				values[#values + 1] = false
				ranges[#ranges + 1] = { tonumber(lo), tonumber(hi) }
				i = b + 1
			else
				a, b, v = s:find("^(%d+%.?%d*)", i)
				-- a digit glued to letters (e.g. "Level 2" is still a number; "x2y" never happens)
				if a then
					out[#out + 1] = "#"
					values[#values + 1] = tonumber(v)
					ranges[#ranges + 1] = false
					i = b + 1
				else
					out[#out + 1] = s:sub(i, i)
					i = i + 1
				end
			end
		end
	end
	local tpl = table.concat(out):gsub("%+#", "#"):gsub("%-#", "#"):lower()
	return tpl, values, ranges
end
M.templateOf = templateOf

local function stripLineTags(line)
	line = line:gsub("^{[^}]*}", "")
	while line:match("^{[^}]*}") do line = line:gsub("^{[^}]*}", "") end
	-- trailing markers the game adds: " (fractured)", " (desecrated)", " (crafted)", " (rune)"...
	line = line:gsub(" %((%a+)%)$", "")
	return line
end

-- ---------------------------------------------------------------------------------------------
-- Mod pool for a base

local DESECRATED_TAGS = { ulaman_mod = true, amanamu_mod = true, kurgal_mod = true, unveiled_mod = true }
local function isDesecratedOnly(mod)
	for _, tag in ipairs(mod.modTags or {}) do
		if DESECRATED_TAGS[tag] then return true end
	end
	return false
end

--- Estimated spawn weight. GGG does not ship real weights for PoE2 (the data only says whether a
-- mod can roll on a base), so we model the common pattern: the best tiers of a family are rarer.
-- `override` (modId -> weight) replaces the estimate when the app has a better table.
local TOP_TIER_FACTORS = { 0.25, 0.5, 0.75 }
local function estimateWeight(rankFromTop, override, modId)
	if override and override[modId] then return override[modId] end
	return 1000 * (TOP_TIER_FACTORS[rankFromTop + 1] or 1)
end

--- All prefixes/suffixes that can roll on this base (ignoring item level), grouped by family.
-- returns list of entries { id, mod, type, group, level, tier, tierCount, weight }
local function basePool(item, weightOverride)
	local byGroup = {}
	for modId, mod in pairs(item.affixes or {}) do
		if (mod.type == "Prefix" or mod.type == "Suffix") and not isDesecratedOnly(mod) and item:GetModSpawnWeight(mod) > 0 then
			local key = mod.type .. "|" .. (mod.group or modId)
			byGroup[key] = byGroup[key] or {}
			t_insert(byGroup[key], { id = modId, mod = mod })
		end
	end
	local pool = {}
	for _, list in pairs(byGroup) do
		t_sort(list, function(a, b) return a.mod.level > b.mod.level end)
		for rank, e in ipairs(list) do
			e.type = e.mod.type
			e.group = e.mod.group or e.id
			e.level = e.mod.level
			e.tier = rank
			e.tierCount = #list
			e.weight = estimateWeight(rank - 1, weightOverride, e.id)
			t_insert(pool, e)
		end
	end
	t_sort(pool, function(a, b)
		if a.type ~= b.type then return a.type < b.type end
		if a.group ~= b.group then return a.group < b.group end
		return a.tier < b.tier
	end)
	return pool
end

-- Índice para reconhecer afixos copiados, incluindo os que não saem em moedas comuns.
local function affixIndex(item, pool)
	local entries, indexed = {}, {}
	for _, e in ipairs(pool) do
		t_insert(entries, e)
		indexed[e.id] = true
	end
	-- item.affixes pode ser data.itemMods.Item inteiro (todas as classes): além do pool, só entram
	-- mods profanados que rolam nesta base (peso > 0) e mods de essência desta classe de item.
	local extra = {}
	local function add(id, mod, desecrated)
		if indexed[id] then return end
		indexed[id] = true
		t_insert(extra, { id = id, mod = mod, type = mod.type or "Suffix", group = mod.group or id,
			level = mod.level, desecrated = desecrated })
	end
	for id, mod in pairs(item.affixes or {}) do
		if (mod.type == "Prefix" or mod.type == "Suffix") and isDesecratedOnly(mod) and item:GetModSpawnWeight(mod) > 0 then
			add(id, mod, true)
		end
	end
	for id, mod in pairs(data.itemMods.Desecrated) do
		if isDesecratedOnly(mod) and item:GetModSpawnWeight(mod) > 0 then
			add(id, mod, true)
		end
	end
	local itemType = (item.type == "Staff" and item.base and item.base.subType) or item.type
	for _, ess in pairs(data.essences or {}) do
		local modId = ess.mods and ess.mods[itemType]
		if modId then
			local mod = (item.affixes and item.affixes[modId]) or data.itemMods.Exclusive[modId]
			if mod and (mod.type == "Prefix" or mod.type == "Suffix") then
				add(modId, mod, isDesecratedOnly(mod))
			end
		end
	end
	-- Ordem determinística (pairs não é): desempata por id.
	t_sort(extra, function(a, b) return a.id < b.id end)
	for _, e in ipairs(extra) do
		t_insert(entries, e)
	end
	local index = {}
	for _, e in ipairs(entries) do
		e.templates = {}
		for i, line in ipairs(e.mod) do
			local tpl, _, ranges = templateOf(line)
			e.templates[i] = { tpl = tpl, ranges = ranges }
		end
		local key = e.templates[1] and e.templates[1].tpl
		if key then
			index[key] = index[key] or {}
			t_insert(index[key], e)
		end
	end
	return index
end

-- How well copied lines fit a pool entry. Returns a score (higher is better) or nil.
local function fitScore(entry, lines)
	if #entry.templates ~= #lines then return nil end
	local score = 0
	for i, t in ipairs(entry.templates) do
		local l = lines[i]
		if t.tpl ~= l.tpl then return nil end
		for k, r in ipairs(t.ranges) do
			local v = l.values[k]
			if r and v then
				local lo, hi = m_min(r[1], r[2]), m_max(r[1], r[2])
				if v >= lo - 1e-6 and v <= hi + 1e-6 then
					score = score + 2
				elseif not entry.tier then
					return nil
				else
					score = score - 1
				end
			end
			-- When the copy carried the range too, it must match exactly.
			local cr = l.ranges[k]
			if r and cr then
				if m_abs(cr[1] - r[1]) < 1e-6 and m_abs(cr[2] - r[2]) < 1e-6 then
					score = score + 5
				else
					return nil
				end
			end
		end
	end
	return score
end

-- ---------------------------------------------------------------------------------------------
-- Reading the copied item

--- Advanced copy (Ctrl+Alt+C): "{ Prefix Modifier "Stout" (Tier: 6) — Life }" headers followed by lines.
local function parseBlocks(text)
	local blocks = {}
	local cur
	for line in (text:gsub("\r", "") .. "\n"):gmatch("([^\n]*)\n") do
		local header = line:match("^{ (.+) }$")
		if header then
			cur = {
				header = header,
				lines = {},
				prefix = header:find("Prefix Modifier") ~= nil,
				suffix = header:find("Suffix Modifier") ~= nil,
				implicit = header:find("Implicit Modifier") ~= nil,
				desecrated = header:find("Desecrated") ~= nil,
				fractured = header:find("Fractured") ~= nil,
				crafted = header:find("Crafted") ~= nil or header:find("Essence") ~= nil,
				affix = (header:match('Modifier "([^"]*)"') or "") ~= "" and header:match('Modifier "([^"]*)"') or nil,
				tier = tonumber(header:match("Tier: (%d+)") or header:match("Rank: (%d+)") or ""),
			}
			t_insert(blocks, cur)
		elseif line == "--------" or line == "" then
			cur = nil
		elseif cur and not line:match("^%(") then
			t_insert(cur.lines, stripLineTags(line))
		end
	end
	return blocks
end

local function linesInfo(rawLines)
	local out = {}
	for i, l in ipairs(rawLines) do
		local tpl, values, ranges = templateOf(l)
		out[i] = { text = l, tpl = tpl, values = values, ranges = ranges }
	end
	return out
end

local function bestEntry(candidates, lines, want)
	local best, bestScore
	for _, e in ipairs(candidates or {}) do
		if (not want.type or e.type == want.type) and (not e.desecrated or want.desecrated ~= false) then
			local s = fitScore(e, lines)
			if s then
				if want.affix and e.mod.affix == want.affix then s = s + 3 end
				if want.tier and e.tier == want.tier then s = s + 2 end
				if not bestScore or s > bestScore then best, bestScore = e, s end
			end
		end
	end
	return best
end

--- Works out the explicit affixes of the item.
-- returns list of { entry (pool entry or nil), type, lines = {text...}, fractured, desecrated, crafted, roll }
local function readAffixes(item, text, index)
	local affixes = {}
	local blocks = parseBlocks(text)
	local advanced = false
	for _, b in ipairs(blocks) do
		if b.prefix or b.suffix then
			advanced = true
			local info = linesInfo(b.lines)
			local entry = info[1] and bestEntry(index[info[1].tpl], info, {
				type = b.prefix and "Prefix" or "Suffix", affix = b.affix, tier = b.tier, desecrated = b.desecrated,
			})
			t_insert(affixes, {
				entry = entry, type = b.prefix and "Prefix" or "Suffix", lines = b.lines, info = info,
				fractured = b.fractured, desecrated = b.desecrated, crafted = b.crafted,
				gameTier = b.tier, affixName = b.affix,
			})
		elseif b.implicit then
			advanced = true
		end
	end
	if not advanced then
		-- Plain copy: PoB already split out the explicit lines; match them to mods, preferring
		-- multi-line (hybrid) mods when consecutive lines fit one.
		local lines = {}
		for _, ml in ipairs(item.explicitModLines or {}) do
			t_insert(lines, { raw = ml, text = stripLineTags(ml.line) })
		end
		local i = 1
		while i <= #lines do
			local matched
			for span = 3, 1, -1 do
				if i + span - 1 <= #lines then
					local texts = {}
					for k = i, i + span - 1 do t_insert(texts, lines[k].text) end
					local info = linesInfo(texts)
					local raw = lines[i].raw
					local entry = bestEntry(index[info[1].tpl], info, { desecrated = raw.desecrated })
					if entry then
						t_insert(affixes, {
							entry = entry, type = entry.type, lines = texts, info = info,
							fractured = raw.fractured, desecrated = raw.desecrated, crafted = raw.crafted,
						})
						i = i + span
						matched = true
						break
					end
				end
			end
			if not matched then
				local raw = lines[i].raw
				t_insert(affixes, {
					type = raw.prefix and "Prefix" or raw.suffix and "Suffix" or nil,
					lines = { lines[i].text }, info = linesInfo({ lines[i].text }),
					fractured = raw.fractured, desecrated = raw.desecrated, crafted = raw.crafted,
				})
				i = i + 1
			end
		end
	end
	-- Roll quality (0..1) inside the tier's range, averaged over the mod's numbers.
	for _, a in ipairs(affixes) do
		if a.entry then
			local sum, n = 0, 0
			for li, t in ipairs(a.entry.templates) do
				for k, r in ipairs(t.ranges) do
					local v = a.info[li] and a.info[li].values[k]
					if r and v and r[2] ~= r[1] then
						local q = (v - r[1]) / (r[2] - r[1])
						sum, n = sum + m_max(0, m_min(1, q)), n + 1
					end
				end
			end
			a.roll = n > 0 and sum / n or nil
		end
	end
	return affixes, advanced
end

-- ---------------------------------------------------------------------------------------------
-- Simulation in PoB

local SLOT_BY_TYPE = {
	["Helmet"] = { "Helmet" }, ["Body Armour"] = { "Body Armour" }, ["Gloves"] = { "Gloves" },
	["Boots"] = { "Boots" }, ["Belt"] = { "Belt" }, ["Amulet"] = { "Amulet" },
	["Ring"] = { "Ring 1", "Ring 2" },
	["Shield"] = { "Weapon 2" }, ["Focus"] = { "Weapon 2" }, ["Quiver"] = { "Weapon 2" }, ["Buckler"] = { "Weapon 2" },
}
local function slotsFor(item)
	return SLOT_BY_TYPE[item.type] or { "Weapon 1" }
end

local STAT_KEYS = {
	"FullDPS", "CombinedDPS", "Life", "EnergyShield", "Mana", "Spirit", "TotalEHP", "Armour", "Evasion",
	"FireResist", "ColdResist", "LightningResist", "ChaosResist", "Str", "Dex", "Int", "MovementSpeedMod",
	"ReqStr", "ReqDex", "ReqInt",
}
local function pick(output)
	local out = {}
	for _, k in ipairs(STAT_KEYS) do
		local v = output[k]
		if type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge then out[k] = v end
	end
	return out
end

-- Why the character can't use the item as the numbers suggest: its level requirement is
-- above the character's, or wearing it leaves an attribute short (in PoE2 the item or gem
-- whose requirement is not met stops working, but PoB still counts it).
local function wearWarnings(base, st, levelReq)
	local out = {}
	local level = build and tonumber(build.characterLevel)
	if level and level > 1 and (levelReq or 0) > level then
		t_insert(out, string.format("pede nível %d e o personagem é nível %d", levelReq, level))
	end
	for _, a in ipairs({ { "Str", "força" }, { "Dex", "destreza" }, { "Int", "inteligência" } }) do
		local missing = (st["Req" .. a[1]] or 0) - (st[a[1]] or 0)
		if missing > 0 and (base[a[1]] or 0) >= (base["Req" .. a[1]] or 0) then
			t_insert(out, string.format("falta %d de %s para os requisitos", math.ceil(missing), a[2]))
		end
	end
	return out
end

local function pct(new, base)
	if not base or m_abs(base) < 1e-9 then return 0 end
	return 100 * ((new or 0) - base) / base
end

--- Builds PoB item text from a header (everything up to the implicits) plus explicit lines.
local function splitRaw(item)
	local saved = item.crafted
	item.crafted = false
	local raw = item:BuildRaw()
	item.crafted = saved
	local lines = {}
	for l in (raw .. "\n"):gmatch("([^\n]*)\n") do t_insert(lines, l) end
	local header, explicit = {}, {}
	local implicitsAt, implicitCount
	for i, l in ipairs(lines) do
		local n = l:match("^Implicits: (%d+)$")
		if n then implicitsAt, implicitCount = i, tonumber(n) break end
	end
	assert(implicitsAt, "PoB item without implicit section")
	for i = 1, implicitsAt + implicitCount do t_insert(header, lines[i]) end
	for i = implicitsAt + implicitCount + 1, #lines do
		if lines[i] ~= "" then t_insert(explicit, lines[i]) end
	end
	return header, explicit
end

local function lineKey(line)
	return (templateOf(stripLineTags(line)))
end

local function midRollLines(entry, roll)
	local out = {}
	for _, line in ipairs(entry.mod) do
		t_insert(out, itemLib.applyRange(line, roll or 0.5))
	end
	return out
end

-- ---------------------------------------------------------------------------------------------
-- Handler

--- params: { text, statWeights = { dps, ehp }, weights = { modId = weight }, slot? }
function M.analyze(p)
	assert(type(p.text) == "string" and p.text ~= "", "text is required")
	local text = p.text:gsub("\r", "")
	local item = new("Item"):Item(text)
	if not item.base then
		error("não reconheci este item (base desconhecida)")
	end
	if item.rarity ~= "NORMAL" and item.rarity ~= "MAGIC" and item.rarity ~= "RARE" then
		error("só itens normais, mágicos ou raros podem ser melhorados com moedas")
	end
	local unidentified = ("\n" .. text .. "\n"):find("\nUnidentified\n", 1, true) ~= nil
	local pool = unidentified and {} or basePool(item, p.weights)
	local index = unidentified and {} or affixIndex(item, pool)
	local affixes, advanced = readAffixes(item, text, index)

	local ilvl = item.itemLevel or 1
	local charLevel = build and build.characterLevel
	local buildLoaded = build and build.itemsTab and #(build.itemsTab.orderedSlots or {}) > 0 and p.useBuild ~= false

	-- Existing groups block their family from rolling again.
	local usedGroups = {}
	local nPrefix, nSuffix = 0, 0
	for _, a in ipairs(affixes) do
		if a.entry then usedGroups[a.entry.type .. "|" .. a.entry.group] = true end
		if a.type == "Prefix" then nPrefix = nPrefix + 1 elseif a.type == "Suffix" then nSuffix = nSuffix + 1 end
	end
	local abyssJewel = item.type == "Jewel" and item.base.subType == "Abyss"
	local rareMaxPerSide = item.type == "Jewel" and not (abyssJewel and item.corrupted) and 2 or 3
	local maxPerSide = unidentified and 0 or item.rarity == "RARE" and rareMaxPerSide or item.rarity == "MAGIC" and 1 or 0

	-- Item level gates which tiers can roll at all.
	local rollable = {}
	for _, e in ipairs(pool) do
		if e.level <= ilvl then t_insert(rollable, e) end
	end
	-- In-game tier numbers count only tiers this item level allows? No: the game counts tiers on
	-- the base. Keep e.tier as computed on the base.

	-- Valuation with PoB.
	local wDps = (p.statWeights and p.statWeights.dps) or 1
	local wEhp = (p.statWeights and p.statWeights.ehp) or 0.5
	-- PoB gives movement speed no DPS or EHP value, but players do: by default 1% movement speed
	-- counts like 0.5% DPS.
	local wMove = (p.statWeights and p.statWeights.move) or 0.5
	local header, explicit = splitRaw(item)
	local explicitOwner = {}
	do
		-- Which explicit raw lines belong to which affix (by template, in order).
		local taken = {}
		for ai, a in ipairs(affixes) do
			for _, l in ipairs(a.lines) do
				local key = lineKey(l)
				for ei, el in ipairs(explicit) do
					if not taken[ei] and lineKey(el) == key then
						taken[ei] = true
						explicitOwner[ei] = ai
						break
					end
				end
			end
		end
	end

	local function textWith(removeIdx, addLines)
		local out = {}
		for _, l in ipairs(header) do t_insert(out, l) end
		for ei, el in ipairs(explicit) do
			if not (removeIdx and explicitOwner[ei] == removeIdx) then t_insert(out, el) end
		end
		for _, l in ipairs(addLines or {}) do t_insert(out, l) end
		return table.concat(out, "\n")
	end

	-- PoB replaces non-ASCII letters in names; keep the name as the game wrote it.
	local name = item.name
	do
		local lines, n = {}, {}
		for l in (text .. "\n"):gmatch("([^\n]*)\n") do lines[#lines + 1] = l end
		for i, l in ipairs(lines) do
			if l:match("^Rarity:") then
				for j = i + 1, #lines do
					if lines[j] == "--------" or lines[j] == "" then break end
					n[#n + 1] = lines[j]
				end
				break
			end
		end
		if #n > 0 then name = table.concat(n, ", ") end
	end
	local result = {
		item = {
			name = name, base = item.baseName, type = item.type, rarity = item.rarity,
			itemLevel = ilvl, levelReq = item.requirements and item.requirements.level or 0,
			baseLevelReq = item.base.req and item.base.req.level or 0,
			runeLevelReq = item.requirements and item.requirements.runeLevel or 0,
			corrupted = item.corrupted or false, mirrored = item.mirrored or false,
			sanctified = item.sanctified or false, quality = item.quality or 0,
			unidentified = unidentified, abyssJewel = abyssJewel,
			advancedCopy = advanced,
		},
		charLevel = charLevel,
		maxPrefixes = maxPerSide, maxSuffixes = maxPerSide,
		prefixes = nPrefix, suffixes = nSuffix,
		buildLoaded = buildLoaded and true or false,
		affixes = {}, pool = {},
	}
	if unidentified then return result end

	local calcFunc, baseOut, base, slot, dpsKey
	local function gainOf(stats)
		local dps = pct(stats[dpsKey], base[dpsKey])
		local ehp = pct(stats.TotalEHP, base.TotalEHP)
		local move = 100 * ((stats.MovementSpeedMod or 1) - (base.MovementSpeedMod or 1))
		return dps * wDps + ehp * wEhp + move * wMove, dps, ehp
	end
	local function simulate(txt)
		local it = new("Item"):Item(txt)
		local out = pick(calcFunc({ repSlotName = slot, repItem = it }))
		return out
	end
	local function delta(stats, ref)
		local d = {}
		for _, k in ipairs(STAT_KEYS) do
			if stats[k] and ref[k] and stats[k] ~= ref[k] then d[k] = stats[k] - ref[k] end
		end
		return d
	end

	local current
	if buildLoaded then
		calcFunc, baseOut = build.calcsTab:GetMiscCalculator()
		base = pick(baseOut)
		dpsKey = (base.FullDPS or 0) > 0 and "FullDPS" or "CombinedDPS"
		-- Rings: compare against the weaker equipped ring (the one this item would replace).
		local slots = p.slot and { p.slot } or slotsFor(item)
		local bestGain
		for _, s in ipairs(slots) do
			if build.itemsTab.slots[s] then
				slot = s
				local st = simulate(textWith())
				local g = gainOf(st)
				if not bestGain or g > bestGain then bestGain, current = g, { slot = s, stats = st } end
			end
		end
		if current then slot = current.slot end
	end
	if current then
		local g, dps, ehp = gainOf(current.stats)
		result.slot = slot
		result.current = { gain = g, dpsPct = dps, ehpPct = ehp, diff = delta(current.stats, base),
			warnings = wearWarnings(base, current.stats, result.item.levelReq) }
		local equipped = build.itemsTab.slots[slot] and build.itemsTab.items[build.itemsTab.slots[slot].selItemId]
		result.equipped = equipped and { name = equipped.name, base = equipped.baseName } or nil
	else
		result.buildLoaded = false
	end

	local function tierQuality(e)
		return e.tierCount and e.tierCount > 1 and (e.tierCount - e.tier) / (e.tierCount - 1) or 1
	end

	for ai, a in ipairs(affixes) do
		local out = {
			type = a.type, lines = a.lines, fractured = a.fractured or false, desecrated = a.desecrated or false,
			crafted = a.crafted or false, roll = a.roll, gameTier = a.gameTier,
		}
		if a.entry then
			out.modId = a.entry.id
			out.group = a.entry.group
			out.affix = a.entry.mod.affix
			out.tier = a.entry.tier
			out.tierCount = a.entry.tierCount
			out.level = a.entry.level
			out.tags = a.entry.mod.modTags
			out.range = a.entry.mod
		end
		if current then
			local st = simulate(textWith(ai))
			local g, dps, ehp = gainOf(st)
			-- value of the mod = what the item loses without it
			out.value = result.current.gain - g
			out.dpsPct = result.current.dpsPct - dps
			out.ehpPct = result.current.ehpPct - ehp
			out.diff = delta(current.stats, st)
			-- what a perfect roll would add (for Divine advice)
			if a.entry and a.roll and a.roll < 0.999 then
				local st2 = simulate(textWith(ai, midRollLines(a.entry, 1)))
				out.perfectRollValue = gainOf(st2) - result.current.gain
			end
		elseif a.entry then
			out.value = tierQuality(a.entry)
		end
		out.range = nil
		t_insert(result.affixes, out)
	end

	-- Candidate mods (everything that can roll, including families already on the item,
	-- flagged so the app can exclude them).
	local t0 = os.clock()
	for _, e in ipairs(rollable) do
		local out = {
			modId = e.id, type = e.type, group = e.group, affix = e.mod.affix, tier = e.tier,
			tierCount = e.tierCount, level = e.level, weight = e.weight, lines = midRollLines(e, nil),
			text = table.concat(e.mod, " / "), tags = e.mod.modTags,
			blocked = usedGroups[e.type .. "|" .. e.group] or false,
		}
		if current and not out.blocked then
			local st = simulate(textWith(nil, midRollLines(e, 0.5)))
			local g, dps, ehp = gainOf(st)
			out.value = g - result.current.gain
			out.dpsPct = dps - result.current.dpsPct
			out.ehpPct = ehp - result.current.ehpPct
			out.diff = delta(st, current.stats)
		elseif not current then
			out.value = tierQuality(e)
		end
		t_insert(result.pool, out)
	end
	result.seconds = os.clock() - t0

	-- Essences that guarantee a mod on this item class.
	result.essences = {}
	for currencyId, ess in pairs(data.essences or {}) do
		local modId = ess.mods and ess.mods[item.type]
		if modId then
			local mod = data.itemMods.Item[modId] or data.itemMods.Exclusive[modId]
			if mod and (mod.type == "Prefix" or mod.type == "Suffix") then
				local e = { id = modId, mod = mod, type = mod.type, group = mod.group or modId, level = mod.level }
				local out = {
					name = ess.name, currencyId = currencyId, modId = modId, type = mod.type,
					group = e.group, level = mod.level or 0, text = table.concat(mod, " / "),
					blocked = usedGroups[mod.type .. "|" .. e.group] or false,
				}
				if current and not out.blocked then
					local st = simulate(textWith(nil, midRollLines(e, 0.5)))
					local g = gainOf(st)
					out.value = g - result.current.gain
					out.diff = delta(st, current.stats)
				end
				t_insert(result.essences, out)
			end
		end
	end
	return result
end

--- "Is it worth equipping?" for any equipable item, uniques and corrupted items included.
--- params: { text, statWeights = { dps, ehp, move }, slot? }
function M.compare(p)
	assert(type(p.text) == "string" and p.text ~= "", "text is required")
	local text = p.text:gsub("\r", "")
	local item = new("Item"):Item(text)
	if not item.base then
		error("não reconheci este item (base desconhecida)")
	end
	local result = {
		item = {
			name = item.title and (item.title .. ", " .. item.baseName) or item.name, base = item.baseName,
			type = item.type, rarity = item.rarity, itemLevel = item.itemLevel or 1,
			levelReq = item.requirements and item.requirements.level or 0,
			corrupted = item.corrupted or false, mirrored = item.mirrored or false,
		},
		charLevel = build and build.characterLevel,
		buildLoaded = false,
	}
	local buildLoaded = build and build.itemsTab and #(build.itemsTab.orderedSlots or {}) > 0 and p.useBuild ~= false
	if not buildLoaded then return result end
	local wDps = (p.statWeights and p.statWeights.dps) or 1
	local wEhp = (p.statWeights and p.statWeights.ehp) or 0.5
	local wMove = (p.statWeights and p.statWeights.move) or 0.5
	local calcFunc, baseOut = build.calcsTab:GetMiscCalculator()
	local base = pick(baseOut)
	local dpsKey = (base.FullDPS or 0) > 0 and "FullDPS" or "CombinedDPS"
	local best
	for _, s in ipairs(p.slot and { p.slot } or slotsFor(item)) do
		if build.itemsTab.slots[s] then
			local st = pick(calcFunc({ repSlotName = s, repItem = item }))
			local dps = pct(st[dpsKey], base[dpsKey])
			local ehp = pct(st.TotalEHP, base.TotalEHP)
			local move = 100 * ((st.MovementSpeedMod or 1) - (base.MovementSpeedMod or 1))
			local g = dps * wDps + ehp * wEhp + move * wMove
			if not best or g > best.gain then best = { slot = s, stats = st, gain = g, dps = dps, ehp = ehp } end
		end
	end
	if not best then return result end
	local diff = {}
	for _, k in ipairs(STAT_KEYS) do
		local a, b = best.stats[k], base[k]
		if a and b and a ~= b then diff[k] = a - b end
	end
	result.buildLoaded = true
	result.slot = best.slot
	result.current = { gain = best.gain, dpsPct = best.dps, ehpPct = best.ehp, diff = diff,
		warnings = wearWarnings(base, best.stats, result.item.levelReq) }
	local equipped = build.itemsTab.slots[best.slot] and build.itemsTab.items[build.itemsTab.slots[best.slot].selItemId]
	result.equipped = equipped and { name = equipped.name, base = equipped.baseName } or nil
	return result
end

--- Trade category of an item ("armour.boots", "weapon.bow"...), from PoB's own table.
--- params: { text }
function M.category(p)
	local item = new("Item"):Item((p.text or ""):gsub("\r", ""))
	if not item.base then return {} end
	local tradeHelpers = LoadModule("Classes/TradeHelpers")
	local category = tradeHelpers.getTradeCategory(slotsFor(item)[1], item)
	return { category = category, type = item.type }
end

function M.register(handlers)
	handlers.craft_analyze = M.analyze
	handlers.equip_compare = M.compare
	handlers.trade_category = M.category
end

return M
