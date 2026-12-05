-- Creates fixtures/character-ranger.json: the example build (fixtures/ranger-lightning-arrow.txt)
-- written as GGG's /character/poe2/{name} answer, so the account import can be tested
-- without an OAuth client or network access.
--
-- The headless PoB has no zlib, so decode the build code first (poc/buildcode.mjs), then
-- run from PoB's src/ directory with LUA_PATH as in engine/run-engine.sh:
--   node -e 'import("./poc/buildcode.mjs").then(m => process.stdout.write(m.decodeBuildCode(
--     require("fs").readFileSync("fixtures/ranger-lightning-arrow.txt", "utf8"))))' > /tmp/ranger.xml
--   cd vendor/PathOfBuilding-PoE2/src
--   luajit ../../../poc/make-character-fixture.lua /tmp/ranger.xml ../../../fixtures/character-ranger.json

local xmlFile, outFile = arg[1], arg[2]
io.read = function() return nil end
dofile("HeadlessWrapper.lua")
local json = require("dkjson")

loadBuildFromXML(assert(io.open(xmlFile)):read("*a"), "fixture")

local INVENTORY = {
	["Weapon 1"] = "Weapon", ["Weapon 2"] = "Offhand", ["Helmet"] = "Helm", ["Body Armour"] = "BodyArmour",
	["Gloves"] = "Gloves", ["Boots"] = "Boots", ["Amulet"] = "Amulet", ["Ring 1"] = "Ring", ["Ring 2"] = "Ring2",
	["Belt"] = "Belt",
}
local FRAME = { NORMAL = 0, MAGIC = 1, RARE = 2, UNIQUE = 3 }

local function modLines(list)
	local out = {}
	for _, m in ipairs(list or {}) do
		if m.line and m.line ~= "" then out[#out + 1] = m.line end
	end
	return out
end

local equipment = {}
for slotName, inv in pairs(INVENTORY) do
	local slot = build.itemsTab.slots[slotName]
	local item = slot and slot.selItemId ~= 0 and build.itemsTab.items[slot.selItemId]
	if item then
		local entry = {
			id = string.format("%064x", #equipment + 1),
			inventoryId = inv,
			frameType = FRAME[item.rarity],
			name = (item.rarity == "RARE" or item.rarity == "UNIQUE") and item.title or "",
			typeLine = item.baseName,
			baseType = item.baseName,
			ilvl = item.itemLevel or 80,
			identified = true,
			properties = {},
			implicitMods = modLines(item.implicitModLines),
			explicitMods = modLines(item.explicitModLines),
			x = 0, y = 0, w = 2, h = 2,
		}
		if item.quality and item.quality > 0 then
			entry.properties[#entry.properties + 1] = { name = "[Quality]", values = { { "+" .. item.quality .. "%", 1 } }, displayMode = 0 }
		end
		equipment[#equipment + 1] = entry
	end
end
table.sort(equipment, function(a, b) return a.inventoryId < b.inventoryId end)

local function gemEntry(gem)
	local effect = gem.gemData.grantedEffect
	local name = gem.gemData.name
	local support = effect.support and true or false
	if support then name = name:gsub(" Support$", "") end
	return {
		typeLine = name,
		baseType = name,
		support = support,
		frameType = 4,
		properties = {
			{ name = "Level", values = { { tostring(gem.level), 0 } }, displayMode = 0 },
			{ name = "[Quality]", values = { { "+" .. (gem.quality or 0) .. "%", 1 } }, displayMode = 0 },
		},
	}
end

local skills = {}
for _, group in ipairs(build.skillsTab.socketGroupList) do
	local active, supports = nil, {}
	-- Skills granted by items or the default attack are not in the API's skill list.
	for _, gem in ipairs(group.source and {} or group.gemList) do
		if gem.gemData and gem.gemData.grantedEffect then
			if gem.gemData.grantedEffect.support then
				supports[#supports + 1] = gemEntry(gem)
			elseif not active then
				active = gemEntry(gem)
			end
		end
	end
	if active then
		active.socketedItems = supports
		skills[#skills + 1] = active
	end
end

-- The example build has no passives; take the 24 nearest regular nodes from the class
-- start so the import of the tree is exercised too.
local hashes = {}
local start
for _, node in pairs(build.spec.allocNodes) do
	if node.type == "ClassStart" then start = node end
end
local seen, queue = { [start.id] = true }, { start }
while #queue > 0 and #hashes < 24 do
	local node = table.remove(queue, 1)
	for _, other in ipairs(node.linked) do
		if not seen[other.id] and not other.ascendancyName and other.type ~= "ClassStart"
			and other.type ~= "Mastery" and not other.isAttribute then
			seen[other.id] = true
			hashes[#hashes + 1] = other.id
			queue[#queue + 1] = other
		end
	end
end
table.sort(hashes)

-- The API names the ascendancy by its internal id. The example build has none, so ask for
-- Deadeye ("Ranger1") to exercise that mapping.
local class = "Ranger1"

local character = {
	id = string.rep("ab", 32),
	name = "FixtureRanger",
	realm = "poe2",
	class = class,
	league = "Standard",
	level = 80,
	experience = 0,
	equipment = equipment,
	skills = skills,
	jewels = {},
	passives = {
		hashes = hashes,
		specialisations = {},
		skill_overrides = {},
		jewel_data = {},
		quest_stats = {},
	},
}

local out = assert(io.open(outFile, "w"))
out:write(json.encode({ character = character }, { indent = true }))
out:close()
print(string.format("%s: %d items, %d skills, %d passives, class %s", outFile, #equipment, #skills, #hashes, class))
