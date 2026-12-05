-- Applies the owner's game mods (texts, colours, graphics, values in memory)
-- while the game runs. The ROM files are never touched: switching a mod off
-- gives the original game back. Expects INSERT_PIZZA_MODS (made by mods.rs)
-- and optionally INSERT_PIZZA_MODS_REPORT, a file that says what each change
-- did, and INSERT_PIZZA_EVENTS, where triggered voice lines are announced
-- ("say <id><TAB>seconds" lines: Insert Pizza plays them). Stickers with a
-- trigger are the layout items insert_pizza_sticker_<id>, shown with state 1.
-- Nothing here may stop the game: every change runs under pcall.

local machine = manager.machine
local mods = INSERT_PIZZA_MODS or {}
local frame = 0
local lines = {}
local contents = {}

-- MAME's hiscore plugin loads and saves a game's scores only once the game's
-- memory matches its hiscore.dat entry: Ms. Pac-Man's, for one, waits for the
-- "H" of HIGH SCORE on screen. A mod that changes such a text would keep it
-- from ever passing, and the scores would be neither loaded nor saved. So the
-- mods start once that check has passed, or after SCORES_WAIT seconds for a
-- game where it never does. The plugin looks first, in the same frame: when
-- it passes, it at once puts the saved scores in memory, so "passed" is also
-- seen as memory holding exactly the saved file.
local SCORES_WAIT = 30

-- The rows the plugin checks for this game, read the way it reads them
-- (hiscore.dat in the working folder first, then its own); nil when the
-- plugin is off or has nothing for the game.
local function scores_check()
    local plugin = manager.plugins and manager.plugins["hiscore"]
    if not plugin or not plugin.start or emu.softname() ~= "" then return nil end
    local file = io.open("hiscore.dat", "r") or io.open(plugin.directory .. "/hiscore.dat", "r")
    if not file then return nil end
    local match = "^" .. emu.romname() .. ":"
    local lines_found, matching = {}, false
    for line in file:lines() do
        line = line:gsub("[ \t\r\n]*;.+$", "")
        if line:find("^@") then
            if matching then lines_found[#lines_found + 1] = line end
        elseif line:find(match) then
            matching = true
        elseif line:find("^[a-z0-9_,]+:") and matching and #lines_found > 0 then
            break
        end
    end
    file:close()
    local check = { rows = {}, delay = 0 }
    for _, line in ipairs(lines_found) do
        local delay = line:match("^@delay=([.%d]*)")
        if delay then
            check.delay = tonumber(delay) or 0
        else
            local tag, space, offset, length, first, last = line:match("^@([^,]+),([^,]+),([^,]+),([^,]+),([^,]+),([^,]+)")
            local device = tag and machine.devices[tag]
            if not device then return nil end
            local name, kind = space:match("([^/]*)/?([^/]*)")
            local memory = kind == "share" and machine.memory.shares[name] or device.spaces[space]
            if not memory then return nil end
            check.rows[#check.rows + 1] = { memory = memory, address = tonumber(offset, 16), size = tonumber(length, 16),
                first = tonumber(first, 16), last = tonumber(last, 16) }
        end
    end
    if #check.rows == 0 then return nil end
    -- The saved scores, as the plugin names and reads them.
    local home = machine.options.entries.homepath:value():match("([^;]+)")
    local saved = home and io.open(home .. "/hiscore/" .. emu.romname() .. ".hi", "rb")
    if saved then
        check.saved = saved:read("a")
        saved:close()
    end
    return check
end

-- The bytes of the checked rows, in the order of the saved file.
local function checked_bytes(check)
    local bytes = {}
    for _, row in ipairs(check.rows) do
        for i = 0, row.size - 1 do bytes[#bytes + 1] = string.char(row.memory:read_u8(row.address + i)) end
    end
    return table.concat(bytes)
end

local ok_check, waiting = pcall(scores_check)
if not ok_check then waiting = nil end

-- Whether the mods may start: the hiscore plugin has seen the game's memory
-- as it expects it (in this very frame, before any mod changed it).
local function scores_ready(now)
    if not waiting then return true end
    if now >= waiting.delay then
        local passed = true
        for _, row in ipairs(waiting.rows) do
            if row.memory:read_u8(row.address) ~= row.first
                or row.memory:read_u8(row.address + row.size - 1) ~= row.last then
                passed = false
                break
            end
        end
        if passed or (waiting.saved and checked_bytes(waiting) == waiting.saved) then
            waiting = nil
            return true
        end
    end
    if now >= SCORES_WAIT then
        waiting = nil
        return true
    end
    return false
end

local function report()
    if not INSERT_PIZZA_MODS_REPORT then return end
    local file = io.open(INSERT_PIZZA_MODS_REPORT, "w")
    if file then
        file:write(table.concat(lines, "\n"), "\n")
        file:close()
    end
end

local function region(tag)
    local found = machine.memory.regions[tag]
    if not found then error("no memory region " .. tag .. " in this game") end
    return found
end

-- A region's bytes as a string, read once, to search it quickly.
local function bytes_of(tag)
    if contents[tag] then return contents[tag] end
    local source = region(tag)
    if source.size > 64 * 1024 * 1024 then error("region " .. tag .. " is too large to search") end
    local parts, chunk = {}, {}
    for address = 0, source.size - 1 do
        chunk[#chunk + 1] = string.char(source:read_u8(address))
        if #chunk == 4096 then
            parts[#parts + 1] = table.concat(chunk)
            chunk = {}
        end
    end
    parts[#parts + 1] = table.concat(chunk)
    contents[tag] = table.concat(parts)
    return contents[tag]
end

local function write(target, offset, bytes)
    for i = 1, #bytes do target:write_u8(offset + i - 1, bytes:byte(i)) end
end

local function space(change)
    local cpu = machine.devices[change.cpu]
    if not cpu then error("no CPU " .. change.cpu .. " in this game") end
    local found = cpu.spaces[change.space]
    if not found then error(change.cpu .. " has no " .. change.space .. " space") end
    return found
end

local function palette(change)
    local found = machine.palettes[change.palette]
    if not found then error("no palette " .. change.palette .. " in this game") end
    local indirect = change.indirect
    if indirect == nil then indirect = found.indirect_entries > 0 end
    local size = indirect and found.indirect_entries or found.entries
    if change.index >= size then error("colour " .. change.index .. " is past the end (" .. size .. ")") end
    return found, indirect
end

-- Changes that must be made again at every frame, because the game itself
-- writes there (RAM values, palettes held in RAM).
local function repeat_change(change)
    if change.kind == "poke" then
        local target = space(change)
        for i = 1, #change.bytes do target:write_u8(change.address + i - 1, change.bytes:byte(i)) end
    elseif change.kind == "color" then
        local found, indirect = palette(change)
        local rgb = change.colors[(math.floor(frame / change.frames) % #change.colors) + 1]
        if indirect then found:set_indirect_color(change.index, rgb) else found:set_pen_color(change.index, rgb) end
    end
end

-- A number the game keeps in memory, read for a trigger: in a CPU's
-- address space, or in RAM named by the driver (space "share").
local function read_number(when)
    local target
    if when.space == "share" then
        target = machine.memory.shares[when.cpu]
        if not target then error("no memory share " .. when.cpu .. " in this game") end
    else
        target = space(when)
    end
    local value = 0
    for i = 0, when.bytes - 1 do
        local index = when.little and (when.bytes - 1 - i) or i
        local byte = target:read_u8(when.address + index)
        if when.bcd then
            value = value * 100 + (byte >> 4) * 10 + (byte & 15)
        else
            value = value * 256 + byte
        end
    end
    return value
end

-- Numbers in memory wait for a coin or START: the demo and the power-on
-- tests move them too.
local starters = {}
for _, port in pairs(machine.ioport.ports) do
    for name, field in pairs(port.fields) do
        if name:match("^Coin %d") or name:match("Start") then starters[#starters + 1] = field end
    end
end
local started = false
local function game_started()
    if started then return true end
    for _, field in ipairs(starters) do
        local ok, pressed = pcall(function()
            return (field.port:read() & field.mask) ~= (field.defvalue & field.mask)
        end)
        if ok and pressed then started = true end
    end
    return started
end

-- Show or hide a sticker in every view that has it (the screen's and
-- the snapshots').
local function show_sticker(id, state)
    for _, target in pairs(machine.render.targets) do
        local view = target.current_view
        local item = view and view.items["insert_pizza_sticker_" .. id]
        if item then item:set_state(state) end
    end
end

-- Graphics laid out like MAME's gfx_layout (see mods.rs Layout): bit 0 is
-- the top bit of the first byte; plane 1 is the top bit of the pen.
-- Shared with lab.lua, which reads graphics for the AI.
function insert_pizza_gfx_planes(layout, source)
    local bits = source.size * 8
    local planes = {}
    for i, plane in ipairs(layout.planes) do
        if type(plane) == "table" then
            planes[i] = bits * plane[1] // plane[2] + plane[3]
        else
            planes[i] = plane
        end
    end
    return planes
end

function insert_pizza_gfx_pixel(source, layout, planes, base, x, y)
    local start = base + layout.xs[x + 1] + layout.ys[y + 1]
    local pen = 0
    for _, plane in ipairs(planes) do
        local bit = start + plane
        local byte = source:read_u8(bit // 8)
        pen = (pen << 1) | ((byte >> (7 - bit % 8)) & 1)
    end
    return pen
end

function insert_pizza_gfx_paint(source, layout, planes, base, x, y, pen)
    local start = base + layout.xs[x + 1] + layout.ys[y + 1]
    local count = #planes
    for i, plane in ipairs(planes) do
        local bit = start + plane
        local address = bit // 8
        local mask = 1 << (7 - bit % 8)
        local byte = source:read_u8(address)
        if (pen >> (count - i)) & 1 == 1 then byte = byte | mask else byte = byte & ~mask end
        source:write_u8(address, byte & 0xff)
    end
end

-- Returns what happened, in words, and whether to repeat it every frame.
local function apply(change)
    if change.kind == "replace" then
        local haystack = bytes_of(change.region)
        local target = region(change.region)
        local count, from = 0, 1
        while true do
            local at = string.find(haystack, change.find, from, true)
            if not at then break end
            write(target, at - 1, change.replace)
            count = count + 1
            from = at + #change.find
        end
        contents[change.region] = nil
        if count == 0 then return "NOT FOUND: nothing changed", false end
        return "replaced " .. count .. " time(s)", false
    elseif change.kind == "write" then
        local target = region(change.region)
        if change.offset + #change.bytes > target.size then error("past the end of " .. change.region) end
        if change.was then
            for i = 1, #change.was do
                if target:read_u8(change.offset + i - 1) ~= change.was:byte(i) then
                    return "SKIPPED: the bytes there are not the expected ones (another version of the game?)", false
                end
            end
        end
        write(target, change.offset, change.bytes)
        contents[change.region] = nil
        return "written", false
    elseif change.kind == "intercept" then
        local target = space(change)
        if target.data_width ~= 8 then error("on_game_write works on 8-bit CPUs for now") end
        local first, last = change.address, change.address + #change.bytes - 1
        change.tap = target:install_write_tap(first, last, "insert-pizza-mod", function(offset, data, mask)
            local i = offset - first + 1
            if i >= 1 and i <= #change.bytes and (not change.when or data == change.when:byte(i)) then
                return change.bytes:byte(i)
            end
            return data
        end)
        return "watching the game's writes", false
    elseif change.kind == "pen_link" then
        local found = machine.palettes[change.palette]
        if not found then error("no palette " .. change.palette .. " in this game") end
        if change.pen >= found.entries or change.entry >= found.indirect_entries then error("pen or colour table entry past the end") end
        found:set_pen_indirect(change.pen, change.entry)
        return "pen " .. change.pen .. " now uses colour table entry " .. change.entry, false
    elseif change.kind == "poke" then
        repeat_change(change)
        return change.every_frame and "written, and again at every frame" or "written", change.every_frame
    elseif change.kind == "color" then
        repeat_change(change)
        if #change.colors > 1 then return #change.colors .. " colours taking turns", true end
        return "colour set, kept at every frame", true
    elseif change.kind == "draw" then
        local target = region(change.region)
        local layout = change.layout
        local planes = insert_pizza_gfx_planes(layout, target)
        local base = change.offset * 8 + change.tile * layout.increment
        local last = base + layout.xs[layout.width] + layout.ys[layout.height]
        for _, plane in ipairs(planes) do
            if (last + plane) // 8 >= target.size then error("the graphics go past the end of " .. change.region) end
        end
        local painted = 0
        for r, row in ipairs(change.rows) do
            for c = 1, #row do
                local pen = row:byte(c)
                if pen ~= 255 then
                    insert_pizza_gfx_paint(target, layout, planes, base, change.x + c - 1, change.y + r - 1, pen)
                    painted = painted + 1
                end
            end
        end
        contents[change.region] = nil
        return "painted " .. painted .. " pixels", false
    elseif change.kind == "sticker" or change.kind == "say" then
        change.react = true
        if change.when and not change.when.at then
            read_number(change.when) -- fails here if the address is wrong
        end
        if change.kind == "sticker" and not change.when then return "sticker shown all the time", false end
        return "waiting for its moment", false
    end
    error("unknown change " .. tostring(change.kind))
end

local function announce(line)
    if not INSERT_PIZZA_EVENTS then return end
    local file = io.open(INSERT_PIZZA_EVENTS, "a")
    if file then
        file:write(line, "\n")
        file:close()
    end
end

-- Whether a trigger fires at this frame.
local function fires(change, now)
    local when = change.when
    if when.at then
        if not change.fired and now >= when.at then
            change.fired = true
            return true
        end
        return false
    end
    local value = read_number(when)
    local before = change.last
    change.last = value
    if not when.in_demo and not game_started() then return false end
    if before == nil or value == before then return false end
    if change.ready_at and now < change.ready_at then return false end
    local hit
    if when.test == "becomes" then
        hit = value == when.value
    elseif when.test == "increases" then
        hit = value > before
    elseif when.test == "every" then
        hit = value > before and math.floor(value / when.value) > math.floor(before / when.value)
    else
        hit = true
    end
    if hit then change.ready_at = now + (when.cooldown or 0) end
    return hit
end

local function react(mod, c, change, now)
    if change.kind == "sticker" then
        if change.when and fires(change, now) then
            change.hide_at = now + change.seconds
            show_sticker(change.id, 1)
            announce(string.format("show %s\t%.2f", change.id, now))
        elseif change.hide_at and now >= change.hide_at then
            change.hide_at = nil
            show_sticker(change.id, 0)
        end
    elseif change.kind == "say" and fires(change, now) then
        announce(string.format("say %s\t%.2f", change.id, now))
    end
end

local function run(change)
    local ok, what, again = pcall(apply, change)
    if ok then return what, again end
    return "ERROR: " .. tostring(what), false
end

insert_pizza_mods_notifier = emu.add_machine_frame_notifier(function()
    frame = frame + 1
    local now = machine.time:as_double()
    local changed = false
    local ready = scores_ready(now)
    for m, mod in ipairs(mods) do
        if not mod.done and now >= mod.after and ready then
            mod.done = true
            changed = true
            for c, change in ipairs(mod.changes) do
                local what, again = run(change)
                change.again = again
                lines[#lines + 1] = string.format("%s\t%d\t%s", mod.name, c, what)
            end
        elseif mod.done then
            for c, change in ipairs(mod.changes) do
                if change.again then pcall(repeat_change, change) end
                if change.react then
                    local ok, problem = pcall(react, mod, c, change, now)
                    if not ok then
                        change.react = false
                        lines[#lines + 1] = string.format("%s\t%d\tERROR: %s", mod.name, c, tostring(problem))
                        changed = true
                    end
                end
            end
        end
    end
    if changed then report() end
end)
