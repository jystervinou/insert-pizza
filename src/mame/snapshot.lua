-- Captures a few attract-mode frames, then exits. Insert Pizza keeps the most
-- colorful one as the game's screenshot.
local machine = manager.machine
local moments = { 5, 9, 13, 17, 21, 26, 31, 37 }
local next_moment = 1

insert_pizza_snapshot = emu.add_machine_frame_notifier(function()
    local moment = moments[next_moment]
    if moment and machine.time:as_double() >= moment then
        machine.video:snapshot()
        next_moment = next_moment + 1
        if not moments[next_moment] then
            machine:exit()
        end
    end
end)
