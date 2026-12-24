function fcitx_windows_lua_probe(input, segment)
  if input == "zzlua" then
    yield(Candidate("fcitx_windows_test", segment.start, segment._end,
                    "Lua Works", "rime-lua"))
  end
end

-- What a scheme with word lists in Lua keeps in memory.
local kept = {}
for i = 1, 100000 do
  kept[i] = { i, tostring(i) }
end

-- Schemes ask for a collection on every key. "zzgc" asks five hundred times
-- and says how long that took.
function fcitx_windows_gc_probe(input, segment)
  if input == "zzgc" then
    local started = os.clock()
    for _ = 1, 500 do
      collectgarbage("step")
    end
    local spent = math.floor((os.clock() - started) * 1000)
    -- A translator hands over each candidate with a yield, and a script that
    -- probes for a value does so with a caught error: what one of each costs.
    local rounds = 20000
    local hand_over = coroutine.wrap(function()
      while true do coroutine.yield(1) end
    end)
    started = os.clock()
    for _ = 1, rounds do hand_over() end
    local yield_ns = math.floor((os.clock() - started) * 1e9 / rounds)
    started = os.clock()
    for _ = 1, rounds do pcall(error, "probe") end
    local error_ns = math.floor((os.clock() - started) * 1e9 / rounds)
    yield(Candidate("fcitx_windows_test", segment.start, segment._end,
                    "gc-ms=" .. spent,
                    "yield-ns=" .. yield_ns .. " error-ns=" .. error_ns))
  end
end
