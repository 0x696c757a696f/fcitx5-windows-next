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
    -- The interpreter alone, a small table, a library call, and the objects
    -- Rime hands to a script.
    local function each_ns(work)
      local began = os.clock()
      for i = 1, rounds do work(i) end
      return math.floor((os.clock() - began) * 1e9 / rounds)
    end
    local sum = 0
    local loop_ns = each_ns(function(i) sum = sum + i % 7 end)
    local table_ns = each_ns(function(i) local t = { i, i + 1 }; sum = sum + #t end)
    local string_ns = each_ns(function(i) sum = sum + #("k" .. i) end)
    local library_ns = each_ns(function(i) sum = sum + math.floor(i / 3) end)
    local field_ns = each_ns(function() sum = sum + segment.start end)
    local candidate_ns = each_ns(function()
      local made = Candidate("probe", segment.start, segment._end, "text", "")
      sum = sum + #made.text
    end)
    yield(Candidate("fcitx_windows_test", segment.start, segment._end,
                    "gc-ms=" .. spent,
                    "yield-ns=" .. yield_ns .. " error-ns=" .. error_ns ..
                    " loop-ns=" .. loop_ns .. " table-ns=" .. table_ns ..
                    " string-ns=" .. string_ns .. " library-ns=" .. library_ns ..
                    " field-ns=" .. field_ns .. " candidate-ns=" .. candidate_ns))
  end
end

-- One hundred candidates for "zzlh"; "zzjh" gets the same from JavaScript, so
-- a key costs the same work in both and only the script runtime differs.
function fcitx_windows_lua_hundred(input, segment)
  if input == "zzlh" then
    for i = 1, 100 do
      yield(Candidate("fcitx_windows_test", segment.start, segment._end,
                      "lua" .. i, "n" .. (i * 7 % 13)))
    end
  end
end
