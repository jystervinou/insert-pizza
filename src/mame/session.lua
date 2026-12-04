-- Insert Pizza in-game companion. Insert Pizza prepends an `INSERT_PIZZA`
-- table with the resolved settings for this launch (profile, free play,
-- labels, overrides).
--
-- * keyboard profile: laptop friendly keys, applied to MAME's input type
--   defaults for this session only (gamepad and mouse assignments are kept)
-- * per-game input overrides from Insert Pizza settings
-- * free play: START inserts a coin first
-- * a "how to play" card for the first seconds of play
-- * exit: Esc, both Start buttons held for two seconds, or Coin + Start held
-- * writes the game's real control names and keys for the selector and MCP

local machine = manager.machine
local ioport = machine.ioport
local input = machine.input
local settings = INSERT_PIZZA
-- Words shown in game, in the selector's language (English when missing).
local TEXT = settings.text or {}
local function tr(english)
    return TEXT[english] or english
end

-- Keyboard part of each input type in the laptop profile. Everything that is
-- not a keyboard code (gamepads, mice, light guns) is kept as MAME assigned it.
-- Buttons 1-4 also keep MAME's classic keys (Ctrl, Alt, Space, Shift), so an
-- arcade stick in keyboard mode fires even when it was not detected.
local KEYBOARD = {
    P1_BUTTON1 = { standard = "KEYCODE_Z KEYCODE_LCONTROL" },
    P1_BUTTON2 = { standard = "KEYCODE_X KEYCODE_LALT" },
    P1_BUTTON3 = { standard = "KEYCODE_C KEYCODE_SPACE" },
    P1_BUTTON4 = { standard = "KEYCODE_A KEYCODE_LSHIFT" },
    P1_BUTTON5 = { standard = "KEYCODE_S" },
    P1_BUTTON6 = { standard = "KEYCODE_D" },
    P1_BUTTON7 = { standard = "KEYCODE_V" },
    P1_BUTTON8 = { standard = "KEYCODE_B" },
    P1_PEDAL = { increment = "KEYCODE_Z" },
    P1_PEDAL2 = { increment = "KEYCODE_X" },
    P1_PEDAL3 = { increment = "KEYCODE_C" },
    P1_AD_STICK_Z = { increment = "KEYCODE_W", decrement = "KEYCODE_Q" },
    P2_JOYSTICK_UP = { standard = "KEYCODE_I KEYCODE_R" },
    P2_JOYSTICK_DOWN = { standard = "KEYCODE_K KEYCODE_F" },
    P2_JOYSTICK_LEFT = { standard = "KEYCODE_J KEYCODE_D" },
    P2_JOYSTICK_RIGHT = { standard = "KEYCODE_L KEYCODE_G" },
    P2_BUTTON1 = { standard = "KEYCODE_U" },
    P2_BUTTON2 = { standard = "KEYCODE_O" },
    P2_BUTTON3 = { standard = "KEYCODE_Y" },
    P2_BUTTON4 = { standard = "KEYCODE_H" },
    P2_BUTTON5 = { standard = "KEYCODE_N" },
    P2_BUTTON6 = { standard = "KEYCODE_M" },
    P2_PEDAL = { increment = "KEYCODE_U" },
    P2_PEDAL2 = { increment = "KEYCODE_O" },
    P2_PEDAL3 = { increment = "KEYCODE_Y" },
    START1 = { standard = "KEYCODE_1 KEYCODE_ENTER" },
}
for _, axis in ipairs({ "AD_STICK_X", "PADDLE", "DIAL", "TRACKBALL_X", "LIGHTGUN_X", "POSITIONAL" }) do
    KEYBOARD["P2_" .. axis] = { increment = "KEYCODE_L", decrement = "KEYCODE_J" }
end
for _, axis in ipairs({ "AD_STICK_Y", "PADDLE_V", "DIAL_V", "TRACKBALL_Y", "LIGHTGUN_Y", "POSITIONAL_V" }) do
    KEYBOARD["P2_" .. axis] = { increment = "KEYCODE_K", decrement = "KEYCODE_I" }
end

local function split_alternatives(text)
    local result = {}
    for alternative in (text .. " OR "):gmatch("(.-) OR ") do
        if alternative ~= "" then
            table.insert(result, alternative)
        end
    end
    return result
end

local function set_seq(entry, kind, text)
    local seq
    if text == "" or text == "NONE" then
        seq = emu.input_seq()
    else
        seq = input:seq_from_tokens(text)
    end
    ioport:set_type_seq(entry.type, entry.player, kind, seq)
end

-- Replace the keyboard alternatives of a type sequence, keep the rest.
local function replace_keys(entry, kind, keys)
    local current = input:seq_to_tokens(ioport:type_seq(entry.type, entry.player, kind))
    local parts = {}
    for key in (keys or ""):gmatch("%S+") do
        table.insert(parts, key)
    end
    for _, alternative in ipairs(split_alternatives(current)) do
        if not alternative:find("KEYCODE_", 1, true) and not alternative:find("UNKNOWN", 1, true) then
            table.insert(parts, alternative)
        end
    end
    set_seq(entry, kind, table.concat(parts, " OR "))
end

-- Add keyboard alternatives in front of a type sequence, keep the rest.
local function add_keys(entry, kind, keys)
    local current = input:seq_to_tokens(ioport:type_seq(entry.type, entry.player, kind))
    local parts = {}
    for key in keys:gmatch("%S+") do
        table.insert(parts, key)
    end
    for _, alternative in ipairs(split_alternatives(current)) do
        if not alternative:find("UNKNOWN", 1, true) and alternative ~= keys then
            table.insert(parts, alternative)
        end
    end
    set_seq(entry, kind, table.concat(parts, " OR "))
end

-- Only look types up by token: some OSD input types have no token at all,
-- and asking MAME for their token crashes it.
local UNKNOWN = ioport:token_to_input_type("UNKNOWN")
local entries = {}
local function entry_of(token)
    if entries[token] == nil then
        local kind, player = ioport:token_to_input_type(token)
        entries[token] = (kind ~= UNKNOWN) and { type = kind, player = player } or false
    end
    return entries[token] or nil
end

local DIGITAL = { "JOYSTICK_UP", "JOYSTICK_DOWN", "JOYSTICK_LEFT", "JOYSTICK_RIGHT",
    "START", "SELECT" }
local ANALOG = { "PEDAL", "PEDAL2", "PEDAL3", "PADDLE", "PADDLE_V", "DIAL", "DIAL_V",
    "TRACKBALL_X", "TRACKBALL_Y", "AD_STICK_X", "AD_STICK_Y", "AD_STICK_Z",
    "LIGHTGUN_X", "LIGHTGUN_Y", "POSITIONAL", "POSITIONAL_V" }

local function player_tokens(player, first_button)
    local tokens = {}
    for _, name in ipairs(DIGITAL) do table.insert(tokens, "P" .. player .. "_" .. name) end
    for _, name in ipairs(ANALOG) do table.insert(tokens, "P" .. player .. "_" .. name) end
    for button = first_button or 1, 16 do table.insert(tokens, "P" .. player .. "_BUTTON" .. button) end
    return tokens
end

if settings.profile == "keyboard" then
    for token, wanted in pairs(KEYBOARD) do
        local entry = entry_of(token)
        if entry then
            for kind, keys in pairs(wanted) do
                replace_keys(entry, kind, keys)
            end
        end
    end
    -- F5 needs the fn key on a Mac laptop: P pauses too.
    local pause = entry_of("UI_PAUSE")
    if pause then
        add_keys(pause, "standard", "KEYCODE_P")
    end
    -- Players 3+ and rarely used buttons would collide with the laptop
    -- layout: leave them to gamepads.
    local strip = { "P1_BUTTON9", "P1_BUTTON10", "P1_BUTTON11", "P1_BUTTON12", "P1_BUTTON13",
        "P1_BUTTON14", "P1_BUTTON15", "P1_BUTTON16", "P2_BUTTON7", "P2_BUTTON8", "P2_BUTTON9",
        "P2_BUTTON10", "P2_BUTTON11", "P2_BUTTON12", "P2_AD_STICK_Z" }
    for player = 3, 8 do
        for _, token in ipairs(player_tokens(player)) do table.insert(strip, token) end
    end
    for _, token in ipairs(strip) do
        local entry = entry_of(token)
        if entry then
            for _, kind in ipairs({ "standard", "increment", "decrement" }) do
                replace_keys(entry, kind, "")
            end
        end
    end
end

-- MAME's own menus and hotkeys are locked: a stray button on an arcade panel
-- must never open a menu nobody knows how to leave. Esc (quit, confirmed),
-- pause and screenshot keep working. Per-game overrides below can still
-- bring one back.
if not settings.menus then
    local LOCKED = { "UI_MENU", "UI_CONFIGURE", "UI_ON_SCREEN_DISPLAY", "UI_PAUSE_SINGLE", "UI_ROTATE",
        "UI_ZOOM_IN", "UI_ZOOM_OUT", "UI_ZOOM_DEFAULT", "UI_TOGGLE_UI", "UI_RESET_MACHINE",
        "UI_SOFT_RESET", "UI_SAVE_STATE", "UI_LOAD_STATE", "UI_SAVE_STATE_QUICK", "UI_LOAD_STATE_QUICK",
        "UI_THROTTLE", "UI_FAST_FORWARD", "UI_FRAMESKIP_DEC", "UI_FRAMESKIP_INC", "UI_SHOW_FPS",
        "UI_SHOW_PROFILER", "UI_SHOW_GFX", "UI_TOGGLE_DEBUG", "UI_DEBUG_BREAK", "UI_TOGGLE_CHEAT",
        "UI_RECORD_MNG", "UI_RECORD_AVI", "UI_REWIND_SINGLE", "UI_TIMECODE", "UI_TAPE_START",
        "UI_TAPE_STOP", "UI_DATS", "UI_FAVORITES", "UI_EXPORT", "UI_AUDIT", "UI_PASTE",
        "UI_TOGGLE_AUTOFIRE" }
    for _, token in ipairs(LOCKED) do
        local entry = entry_of(token)
        if entry then
            set_seq(entry, "standard", "")
        end
    end
end

-- Driving games (a pedal, no stick that goes up and down, like Out Run):
-- the arrows drive too, up to speed up and down to brake, as people expect.
local function has_field(token)
    local entry = entry_of(token)
    if not entry then return false end
    for _, port in pairs(ioport.ports) do
        for _, field in pairs(port.fields) do
            if field.enabled and field.type == entry.type and field.player == entry.player then return true end
        end
    end
    return false
end
if settings.profile == "keyboard" and has_field("P1_PEDAL") and not has_field("P1_JOYSTICK_UP")
    and not has_field("P1_AD_STICK_Y") then
    replace_keys(entry_of("P1_PEDAL"), "increment", "KEYCODE_UP KEYCODE_Z")
    if entry_of("P1_PEDAL2") then
        replace_keys(entry_of("P1_PEDAL2"), "increment", "KEYCODE_DOWN KEYCODE_X")
    end
end

for _, override in ipairs(settings.inputs) do
    local entry = entry_of(override[1])
    if entry then
        set_seq(entry, override[2], override[3])
    else
        print("Insert Pizza: unknown input port " .. override[1])
    end
end

-- Token of each player 1 / system type this script displays.
local token_of = {}
for _, token in ipairs(player_tokens(1)) do
    local entry = entry_of(token)
    if entry then token_of[entry.type .. ":" .. entry.player] = token end
end
for _, token in ipairs({ "COIN1", "COIN2", "START1", "START2" }) do
    local entry = entry_of(token)
    if entry then token_of[entry.type .. ":" .. entry.player] = token end
end

-- Fields of this machine -------------------------------------------------

local function find_field(token)
    local entry = entry_of(token)
    if not entry then
        return nil
    end
    for _, port in pairs(ioport.ports) do
        for _, field in pairs(port.fields) do
            if field.type == entry.type and field.player == entry.player and field.enabled then
                return field
            end
        end
    end
end

local coin1, coin2 = find_field("COIN1"), find_field("COIN2")
local start1, start2 = find_field("START1"), find_field("START2")

local function pressed(token)
    local entry = entry_of(token)
    return entry and ioport:type_pressed(entry.type, entry.player)
end

local function key_label(token)
    local label = settings.labels[token]
    if label then
        return label
    end
    local code = input:code_from_token(token)
    return string.upper(input:code_name(code))
end

-- First keyboard key (or keys) of a sequence, for display.
local function keys_of(seq_text)
    local keys = {}
    for _, alternative in ipairs(split_alternatives(seq_text)) do
        if alternative:match("^KEYCODE_[%w_]+$") then
            table.insert(keys, key_label(alternative))
        end
    end
    return table.concat(keys, " / ")
end

local function nice_name(field)
    return string.upper((field.name:gsub("^P%d ", "")))
end

local function json_string(text)
    text = text:gsub('[%c"\\]', function(c)
        return string.format("\\u%04x", c:byte())
    end)
    return '"' .. text .. '"'
end

-- Collect player 1 controls for the overlay and for Insert Pizza.
-- Gamepads MAME sees (their SELECT button is COIN).
local PADS = 0
pcall(function() PADS = #manager.machine.input.device_classes["joystick"].devices end)
local controls = {}
local function collect()
    local joystick = {}
    local seen = {}
    for _, port in pairs(ioport.ports) do
        for _, field in pairs(port.fields) do
            local token = token_of[field.type .. ":" .. field.player]
            if field.enabled and token and not seen[token] and (token:match("^P1_") or token == "COIN1" or token == "START1") then
                seen[token] = true
                local direction = token:match("^P1_JOYSTICK_(%u+)$")
                if direction then
                    joystick[direction] = keys_of(input:seq_to_tokens(field:input_seq("standard")))
                elseif field.is_analog then
                    local more = keys_of(input:seq_to_tokens(field:input_seq("increment")))
                    local less = keys_of(input:seq_to_tokens(field:input_seq("decrement")))
                    local keys = less ~= "" and (less .. " " .. more) or more
                    table.insert(controls, { token = token, name = nice_name(field), keys = keys,
                        seq = input:seq_to_tokens(field:input_seq("increment")) })
                elseif token:match("^P1_BUTTON") or token:match("^P1_PEDAL") then
                    table.insert(controls, { token = token, name = nice_name(field),
                        keys = keys_of(input:seq_to_tokens(field:input_seq("standard"))),
                        seq = input:seq_to_tokens(field:input_seq("standard")) })
                end
            end
        end
    end
    table.sort(controls, function(a, b) return a.token < b.token end)

    -- Merge X/Y axes into one friendly line ("STICK  ARROW KEYS").
    local AXES = { { "P1_AD_STICK_X", "P1_AD_STICK_Y", "STICK" }, { "P1_TRACKBALL_X", "P1_TRACKBALL_Y", "TRACKBALL" },
        { "P1_LIGHTGUN_X", "P1_LIGHTGUN_Y", "AIM" }, { "P1_DIAL", "P1_DIAL_V", "DIAL" }, { "P1_PADDLE", "P1_PADDLE_V", "PADDLE" } }
    local FRIENDLY = { P1_AD_STICK_Z = "THROTTLE", P1_PEDAL = "PEDAL", P1_PEDAL2 = "PEDAL 2", P1_PEDAL3 = "PEDAL 3" }
    local arrows_label = table.concat({ settings.labels.KEYCODE_LEFT or "", settings.labels.KEYCODE_RIGHT or "" }, " ")
    local vertical_label = table.concat({ settings.labels.KEYCODE_UP or "", settings.labels.KEYCODE_DOWN or "" }, " ")
    for _, axes in ipairs(AXES) do
        local x, y
        for index, control in ipairs(controls) do
            if control.token == axes[1] then x = index elseif control.token == axes[2] then y = index end
        end
        local function generic(index)
            return index and controls[index].name:gsub(" ", "") == axes[1]:gsub("^P1_", ""):gsub("_", "")
        end
        if x and (generic(x) or controls[x].name == "AD STICK X") then
            local keys = controls[x].keys
            if y and controls[x].keys == arrows_label and controls[y].keys == vertical_label then
                keys = "ARROW KEYS"
            elseif y then
                keys = controls[x].keys .. " " .. controls[y].keys
            end
            controls[x].name = axes[3]
            controls[x].keys = keys
            if y then table.remove(controls, y) end
        end
    end
    for _, control in ipairs(controls) do
        if FRIENDLY[control.token] and (control.name:match("^AD STICK") or control.name:match("^PEDAL")) then
            control.name = FRIENDLY[control.token]
        end
    end

    if next(joystick) then
        local arrows = joystick.UP == settings.labels.KEYCODE_UP and joystick.DOWN == settings.labels.KEYCODE_DOWN
            and joystick.LEFT == settings.labels.KEYCODE_LEFT and joystick.RIGHT == settings.labels.KEYCODE_RIGHT
        local keys = arrows and "ARROW KEYS"
            or table.concat({ joystick.UP or "", joystick.LEFT or "", joystick.DOWN or "", joystick.RIGHT or "" }, " ")
        table.insert(controls, 1, { token = "P1_JOYSTICK", name = "MOVE", keys = keys, seq = "" })
    end
    local start_seq = start1 and input:seq_to_tokens(start1:input_seq("standard"))
    if not start_seq and coin1 and settings.freeplay and entry_of("START1") then
        -- No start button (Pong): in free play START drops the coin that starts the game.
        local entry = entry_of("START1")
        start_seq = input:seq_to_tokens(ioport:type_seq(entry.type, entry.player, "standard"))
    end
    if start_seq then
        table.insert(controls, { token = "START1", name = settings.freeplay and "START (FREE PLAY)" or "START",
            keys = keys_of(start_seq), seq = start_seq })
    end
    if coin1 and not settings.freeplay then
        local seq = input:seq_to_tokens(coin1:input_seq("standard"))
        table.insert(controls, { token = "COIN1", name = "INSERT COIN", keys = keys_of(seq), seq = seq })
    end
    for _, ui in ipairs({ { "UI_PAUSE", "PAUSE" }, { "UI_SNAPSHOT", "SCREENSHOT" } }) do
        local entry = entry_of(ui[1])
        if entry then
            local seq = input:seq_to_tokens(ioport:type_seq(entry.type, entry.player, "standard"))
            local keys = {}
            for _, alternative in ipairs(split_alternatives(seq)) do
                local key = alternative:match("^(KEYCODE_[%w_]+)")
                if key then table.insert(keys, key_label(key)) end
            end
            table.insert(controls, { token = ui[1], name = ui[2], keys = table.concat(keys, " / "), seq = seq })
        end
    end
    -- Going back, in the words printed on the player's buttons: Esc on a
    -- keyboard, START + COIN on an arcade panel, START + SELECT on a gamepad.
    table.insert(controls, { token = "UI_CANCEL", name = "BACK TO GAMES",
        keys = settings.profile == "arcade" and "HOLD START + COIN" or key_label("KEYCODE_ESC"), seq = "KEYCODE_ESC" })
    if PADS > 0 then
        table.insert(controls, { token = "PAD_BACK", name = "BACK TO GAMES (PAD)", keys = "HOLD START + SELECT", seq = "" })
    end

    if settings.controls_file and settings.controls_file ~= "" then
        local file = io.open(settings.controls_file, "w")
        if file then
            local lines = {}
            for _, control in ipairs(controls) do
                table.insert(lines, string.format('  {"port": %s, "name": %s, "keys": %s, "sequence": %s}',
                    json_string(control.token), json_string(control.name), json_string(control.keys), json_string(control.seq)))
            end
            file:write('{"game": ' .. json_string(settings.game) .. ', "profile": ' .. json_string(settings.profile)
                .. ', "controls": [\n' .. table.concat(lines, ",\n") .. '\n]}\n')
            file:close()
        end
    end
end
collect()

-- Free play and exit gestures -----------------------------------------------

local pulses = {}
local function pulse(field, at, length)
    if field then
        table.insert(pulses, { field = field, on = at, off = at + length })
    end
end

local function credit_and_start(start_field, coins, now)
    local coin = coin1 or coin2
    for i = 0, coins - 1 do
        pulse(coin, now + i * 0.25, 0.12)
    end
    pulse(start_field, now + coins * 0.25 + 0.3, 0.15)
end

-- Holding START or COIN alone for a moment shows how to go back.
local lone_since = nil
local hint_until = -1
local BACK_HINT = (settings.profile == "arcade" and "HOLD START + COIN: BACK TO GAMES")
    or (PADS > 0 and "HOLD START + SELECT: BACK TO GAMES") or nil

local was_start1, was_start2 = false, false
local held_since = nil
local started_at = nil
-- Progress of the hold-to-exit gesture (0..1), shown on screen.
local exit_progress = 0
local EXIT_HOLD = 2
-- How to play card: emulated seconds since it appeared, and when a button hid it.
local card_age = 0
local card_hidden_at = nil
-- Any of these hides the card: the player is playing.
local DISMISS = { "START1", "START2", "COIN1", "COIN2", "P1_JOYSTICK_UP", "P1_JOYSTICK_DOWN",
    "P1_JOYSTICK_LEFT", "P1_JOYSTICK_RIGHT", "P1_BUTTON1", "P1_BUTTON2", "P1_BUTTON3", "P1_BUTTON4",
    "P1_BUTTON5", "P1_BUTTON6", "P2_BUTTON1", "P2_BUTTON2", "UI_SELECT" }
local function anything_pressed()
    for _, token in ipairs(DISMISS) do
        if pressed(token) then
            return true
        end
    end
    return false
end

insert_pizza_frame = emu.add_machine_frame_notifier(function()
    local now = machine.time:as_double()
    started_at = started_at or now

    -- Esc goes through MAME's own quit confirmation (-confirm_quit).
    -- On an arcade panel: hold START + COIN (or both STARTs) for 2 seconds.
    local s1, s2, c1 = pressed("START1"), pressed("START2"), pressed("COIN1")
    card_age = now - started_at
    if settings.overlay and not card_hidden_at and card_age > 0.5 and card_age < 10 and anything_pressed() then
        -- The player is playing: the card fades out right away.
        card_hidden_at = card_age
    end
    if (s1 and s2) or (s1 and c1) then
        if not held_since or now < held_since then
            held_since = now
        end
        exit_progress = math.min(1, (now - held_since) / EXIT_HOLD)
        if now - held_since >= EXIT_HOLD then
            machine:exit()
            return
        end
    else
        held_since = nil
        exit_progress = 0
    end
    if (s1 or c1) and not (s1 and c1) and not s2 then
        if not lone_since or now < lone_since then
            lone_since = now
        end
        if now - lone_since > 0.8 then
            hint_until = card_age + 2.5
        end
    else
        lone_since = nil
    end

    if settings.freeplay and not machine.paused then
        if s1 and not was_start1 and not s2 then
            credit_and_start(start1, 1, now)
        elseif s2 and not was_start2 and not s1 then
            credit_and_start(start2, 2, now)
        end
    end
    was_start1, was_start2 = s1, s2

    for index = #pulses, 1, -1 do
        local item = pulses[index]
        if now >= item.off then
            item.field:clear_value()
            table.remove(pulses, index)
        elseif now >= item.on and not item.active then
            item.active = true
            item.field:set_value(1)
        end
    end
end)

-- How to play card -----------------------------------------------------------

-- os.clock() counts CPU time, not seconds: the card is timed with the
-- emulated clock instead, and pressing START hides it.
local CARD_SECONDS = 8

local function draw_exit_bar()
    if exit_progress <= 0.05 then
        return
    end
    local container = machine.render.ui_container
    local line = manager.ui.line_height
    local top, bottom = 0.42, 0.42 + line * 3
    container:draw_box(0.25, top, 0.75, bottom, 0xffff3ea5, 0xf0120a2a)
    container:draw_text("center", top + line * 0.3, tr("KEEP HOLDING TO EXIT"), 0xffffffff, 0)
    local left, right = 0.29, 0.71
    container:draw_box(left, top + line * 1.6, right, top + line * 2.5, 0xff6de8f7, 0xff120a2a)
    container:draw_box(left, top + line * 1.6, left + (right - left) * exit_progress, top + line * 2.5, 0xffffe04a, 0xffffe04a)
end

local function draw_back_hint()
    if not BACK_HINT or exit_progress > 0.05 or card_age > hint_until then
        return
    end
    local container = machine.render.ui_container
    local line = manager.ui.line_height
    local top = 0.93 - line * 1.6
    container:draw_box(0.12, top, 0.88, top + line * 1.6, 0xffff3ea5, 0xf0120a2a)
    container:draw_text("center", top + line * 0.3, tr(BACK_HINT), 0xffffe04a, 0)
end

emu.register_frame_done(function()
    draw_exit_bar()
    draw_back_hint()
    if not settings.overlay then
        return
    end
    local age = card_age
    local ends = CARD_SECONDS
    if card_hidden_at then
        ends = math.min(ends, card_hidden_at + 0.4)
    end
    if age > ends or manager.ui.menu_active then
        return
    end
    local fade = math.max(0, math.min(1, (ends - age) / (card_hidden_at and 0.4 or 1.2)))
    local alpha = math.floor(fade * 235)
    local function argb(a, rgb)
        return (math.floor(a) << 24) | rgb
    end
    local container = machine.render.ui_container
    local line = manager.ui.line_height
    -- Columns sized to their text, so long names and keys never overlap.
    local function width_of(text)
        local ok, width = pcall(function() return manager.ui:get_string_width(text) end)
        if ok and width then
            return width
        end
        return #text * line * 0.6
    end
    local title = tr("HOW TO PLAY") .. "  -  " .. string.upper(settings.title)
    local hint = tr("ANY BUTTON HIDES THIS")
    local name_width, keys_width = 0, 0
    for _, control in ipairs(controls) do
        name_width = math.max(name_width, width_of(tr(control.name)))
        keys_width = math.max(keys_width, width_of(control.keys ~= "" and tr(control.keys) or "-"))
    end
    local gap, pad = 0.04, 0.03
    local inner = math.max(name_width + gap + keys_width, width_of(title), width_of(hint))
    local half = math.min(0.48, inner / 2 + pad)
    local left, right = 0.5 - half, 0.5 + half
    local name_x = 0.5 - (name_width + gap + keys_width) / 2
    local keys_x = name_x + name_width + gap
    local rows = #controls + 2
    local height = line * (rows + 1.2)
    local top = 0.96 - height
    container:draw_box(left, top, right, 0.96, argb(alpha, 0xff3ea5), argb(alpha * 0.92, 0x120a2a))
    container:draw_box(left, top, right, top + line * 1.25, argb(alpha, 0xff3ea5), argb(alpha, 0xff3ea5))
    container:draw_text("center", top + line * 0.12, title, argb(alpha, 0xffffff), 0)
    for index, control in ipairs(controls) do
        local y = top + line * (index + 0.45)
        container:draw_text(name_x, y, tr(control.name), argb(alpha, 0x6de8f7), 0)
        container:draw_text(keys_x, y, control.keys ~= "" and tr(control.keys) or "-", argb(alpha, 0xffe04a), 0)
    end
    container:draw_text("center", top + line * (#controls + 1.6), hint, argb(alpha * 0.8, 0xb9a7e8), 0)
end)
