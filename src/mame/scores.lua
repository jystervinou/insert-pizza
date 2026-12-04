-- Reads the high scores of INSERT_PIZZA.sets with MAME's own hi2txt decoder
-- (the data plugin's data_hiscore.lua), then exits. MAME runs a tiny game as host:
-- the decoder only reads files, from hi/<set>.hi in the working folder and
-- from the nvram folder. Insert Pizza fills both with copies, never the
-- originals.
--
-- Each set is written to INSERT_PIZZA.out as "@@set name", then "@@ok" and the
-- decoded table, or "@@error" and why.

local out = io.open(INSERT_PIZZA.out, "w")

local function finish()
    out:close()
    manager.machine:exit()
end

local file = io.open(INSERT_PIZZA.decoder, "r")
if not file then
    out:write("@@fatal MAME's data plugin (data_hiscore.lua) was not found\n")
    return finish()
end
local source = file:read("a")
file:close()

-- MAME bug: a single value outside a loop is stored without its row index, so
-- every table built from it fails ("attempt to index a nil value").
source = source:gsub([["arr%['" %.%. elem%["id"%] %.%. "'%] = elem"]], [["arr['" .. elem["id"] .. "'][0] = elem"]])
-- Errors go to Insert Pizza rather than MAME's verbose log.
source = source:gsub('emu%.print_verbose%("error', 'INSERT_PIZZA.error = ("error')
-- The decoder runs outside the plugin system: give it what plugins have.
source = "local _p = function(_, text) return text end\n" .. source
mame_manager = { ui = { options = { entries = { historypath = { value = function() return INSERT_PIZZA.definitions end } } } } }

local chunk, problem = load(source, "data_hiscore", "t", _ENV)
if not chunk then
    out:write("@@fatal ", tostring(problem), "\n")
    return finish()
end
local loaded, decoder = pcall(chunk)
if not loaded then
    out:write("@@fatal ", tostring(decoder), "\n")
    return finish()
end

for _, set in ipairs(INSERT_PIZZA.sets) do
    INSERT_PIZZA.error = nil
    out:write("@@set ", set, "\n")
    local ran, found = pcall(decoder.check, set, nil)
    local text = ran and found and decoder.get()
    if text then
        out:write("@@ok\n", text, "\n")
    else
        local why = ran and INSERT_PIZZA.error or tostring(found)
        out:write("@@error ", (tostring(why or "no definition for this game"):gsub("\n", " ")), "\n")
    end
end
finish()
