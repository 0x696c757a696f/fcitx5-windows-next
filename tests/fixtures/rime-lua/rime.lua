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
    yield(Candidate("fcitx_windows_test", segment.start, segment._end,
                    "gc-ms=" .. spent, #kept .. " kept"))
  end
end
