-- The AI's workbench: runs a game headless (with mods.lua for the mods being
-- tried), can insert a coin and press START, takes screenshots at given
-- moments and lists what the game is made of (memory regions, CPUs,
-- palettes, inputs), then exits. Expects INSERT_PIZZA_LAB:
--   shots = { seconds... }, start_at = seconds or nil, dump = folder or nil,
--   out = file for the listing, stop = seconds, peek = { ... } or nil,
--   hold = { input names pressed over and over from 2 s after START },
--   ram_at = { seconds... } to copy the CPUs' work RAM into the folder ram,
--   graphics = { region, offset, layout, first, count, at, out, palette,
--   first_pen, colors } or nil: tiles read (with the mods applied) into
--   out, one byte per pixel, and the palette's colours into out .. ".pal".

local machine = manager.machine
local lab = INSERT_PIZZA_LAB
local shots = lab.shots or {}
local next_shot = 1

local function listing()
    local out = io.open(lab.out, "w")
    if not out then return end
    local index = 0
    for tag, region in pairs(machine.memory.regions) do
        index = index + 1
        local file = nil
        if lab.dump and region.size <= 16 * 1024 * 1024 then
            file = string.format("%s/%d.bin", lab.dump, index)
            local dump = io.open(file, "wb")
            if dump then
                local chunk = {}
                for address = 0, region.size - 1 do
                    chunk[#chunk + 1] = string.char(region:read_u8(address))
                    if #chunk == 4096 then
                        dump:write(table.concat(chunk))
                        chunk = {}
                    end
                end
                dump:write(table.concat(chunk))
                dump:close()
            end
        end
        out:write(string.format("region\t%s\t%d\t%s\n", tag, region.size, file or ""))
    end
    for tag, device in pairs(machine.devices) do
        local ok, spaces = pcall(function() return device.spaces end)
        if ok and spaces then
            for name, space in pairs(spaces) do
                out:write(string.format("space\t%s\t%s\t%d\n", tag, name, space.address_mask or 0))
            end
        end
    end
    for tag, palette in pairs(machine.palettes) do
        out:write(string.format("palette\t%s\t%d\t%d\n", tag, palette.entries, palette.indirect_entries))
        for index = 0, math.min(palette.indirect_entries, 256) - 1 do
            out:write(string.format("color\t%s\tindirect\t%d\t%06x\n", tag, index, palette:indirect_color(index) & 0xffffff))
        end
        for index = 0, math.min(palette.entries, 256) - 1 do
            local entry = palette.indirect_entries > 0 and palette:pen_indirect(index) or -1
            out:write(string.format("color\t%s\tpen\t%d\t%06x\t%d\n", tag, index, palette:pen_color(index) & 0xffffff, entry))
        end
    end
    for tag, port in pairs(machine.ioport.ports) do
        for name, _ in pairs(port.fields) do
            out:write(string.format("input\t%s\t%s\n", tag, name))
        end
    end
    out:close()
end

local coin, start
for _, port in pairs(machine.ioport.ports) do
    for name, field in pairs(port.fields) do
        if name == "Coin 1" then coin = field end
        if name == "1 Player Start" or name == "Start 1" or name == "P1 Start" then start = start or field end
    end
end

-- The inputs to press over and over, by name.
local held = {}
for _, wanted in ipairs(lab.hold or {}) do
    for _, port in pairs(machine.ioport.ports) do
        for name, field in pairs(port.fields) do
            if name == wanted then held[#held + 1] = field end
        end
    end
end

-- Work RAM: the areas of the CPUs' address spaces mapped to RAM.
local function ram_blocks()
    local blocks, total = {}, 0
    -- RAM named by the driver (a share) is copied too: memory mappers, as
    -- in Out Run, move it at run time away from the map's address. The same
    -- RAM found at a CPU address is listed there (see find_numbers).
    for tag, device in pairs(machine.devices) do
        local ok, spaces = pcall(function() return device.spaces end)
        if ok and spaces then
            for name, target in pairs(spaces) do
                local mapped, map = pcall(function() return target.map end)
                if mapped and map and (name == "program" or name == "data") then
                    for _, entry in pairs(map.entries) do
                        local kind = entry.read and entry.read.handlertype
                        local size = entry.address_end - entry.address_start + 1
                        if kind == "ram" and size >= 16 and size <= 256 * 1024 and total + size <= 1024 * 1024 then
                            total = total + size
                            blocks[#blocks + 1] = { cpu = tag, space = name, target = target, start = entry.address_start, size = size }
                        end
                    end
                end
            end
        end
    end
    for tag, share in pairs(machine.memory.shares) do
        local size = share.size
        if size >= 16 and size <= 256 * 1024 and total + size <= 1024 * 1024 then
            total = total + size
            blocks[#blocks + 1] = { cpu = tag, space = "share", target = share, start = 0, size = size }
        end
    end
    return blocks
end

local function read_graphics(view)
    local source = machine.memory.regions[view.region]
    if not source then error("no memory region " .. view.region .. " in this game") end
    local layout = view.layout
    local planes = insert_pizza_gfx_planes(layout, source)
    local pixels = {}
    for tile = view.first, view.first + view.count - 1 do
        local base = view.offset * 8 + tile * layout.increment
        for y = 0, layout.height - 1 do
            for x = 0, layout.width - 1 do
                local ok, pen = pcall(insert_pizza_gfx_pixel, source, layout, planes, base, x, y)
                pixels[#pixels + 1] = string.char(ok and pen or 0)
            end
        end
    end
    local out = io.open(view.out, "wb")
    out:write(table.concat(pixels))
    out:close()
    local colours = io.open(view.out .. ".pal", "w")
    local palette = view.palette and machine.palettes[view.palette]
    for pen = 0, view.colors - 1 do
        if palette and view.first_pen + pen < palette.entries then
            colours:write(string.format("%06x\n", palette:pen_color(view.first_pen + pen) & 0xffffff))
        end
    end
    colours:close()
end

local ram_moment = 1
local function copy_ram()
    local index = io.open(lab.ram .. "/index.txt", "a")
    if not index then return end
    for b, block in ipairs(ram_blocks()) do
        local file = string.format("%s/%d-%d.bin", lab.ram, ram_moment, b)
        local out = io.open(file, "wb")
        if out then
            local chunk, parts = {}, {}
            for address = block.start, block.start + block.size - 1 do
                chunk[#chunk + 1] = string.char(block.target:read_u8(address))
                if #chunk == 4096 then
                    parts[#parts + 1] = table.concat(chunk)
                    chunk = {}
                end
            end
            parts[#parts + 1] = table.concat(chunk)
            out:write(table.concat(parts))
            out:close()
            index:write(string.format("%d\t%s\t%s\t%d\t%s\n", ram_moment, block.cpu, block.space, block.start, file))
        end
    end
    index:close()
end

local frame = 0
local listed = false
insert_pizza_lab = emu.add_machine_frame_notifier(function()
    local now = machine.time:as_double()
    frame = frame + 1
    if lab.start_at and #held > 0 then
        local pressing = now >= lab.start_at + 3 and (frame % 6) < 3
        for _, field in ipairs(held) do field:set_value(pressing and 1 or 0) end
    end
    local view = lab.graphics
    if view and not view.done and now >= view.at then
        view.done = true
        local ok, problem = pcall(read_graphics, view)
        if not ok then
            local out = io.open(view.out .. ".error", "w")
            if out then out:write(tostring(problem)); out:close() end
        end
    end
    local ram_at = lab.ram_at or {}
    if ram_at[ram_moment] and now >= ram_at[ram_moment] then
        pcall(copy_ram)
        ram_moment = ram_moment + 1
    end
    if not listed and now >= 0.5 then
        listed = true
        pcall(listing)
    end
    if lab.start_at then
        local at = lab.start_at
        if coin then coin:set_value((now >= at and now < at + 0.3) and 1 or 0) end
        if start and not lab.coin_only then start:set_value((now >= at + 1.0 and now < at + 1.3) and 1 or 0) end
    end
    local peek = lab.peek
    if peek and not peek.done and now >= peek.at then
        peek.done = true
        pcall(function()
            local device = machine.devices[peek.cpu]
            local target = device and device.spaces[peek.space]
            local file = io.open(peek.out, "wb")
            if target and file then
                local bytes = {}
                for i = 0, peek.length - 1 do bytes[#bytes + 1] = string.char(target:read_u8(peek.address + i)) end
                file:write(table.concat(bytes))
            end
            if file then file:close() end
        end)
    end
    local moment = shots[next_shot]
    if moment and now >= moment then
        machine.video:snapshot()
        next_shot = next_shot + 1
    end
    if listed and now >= lab.stop and (not lab.peek or lab.peek.done) and not ram_at[ram_moment] and (not view or view.done) then machine:exit() end
end)
