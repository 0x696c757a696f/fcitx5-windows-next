// The JavaScript counterpart of rime.lua: "zzjs" proves the runtime loads,
// "zzjh" yields as many candidates as the Lua "zzlh", and "zzjsbench" measures
// the same small operations as the Lua "zzgc" probe. "zzjsloop" never returns,
// as a broken script would: the engine's time limit has to end it.
import * as os from "os";

const kept = [];
for (let i = 1; i <= 100000; i++) {
  kept.push([i, String(i)]);
}

function eachNs(rounds, work) {
  const began = os.now();
  for (let i = 1; i <= rounds; i++) work(i);
  return Math.floor(((os.now() - began) * 1000) / rounds);
}

export function create() {
  return {
    *translate(input) {
      if (input === "zzjs") {
        yield { text: "JS Works", comment: "rime-js" };
        return;
      }
      if (input === "zzjh") {
        for (let i = 1; i <= 100; i++) {
          yield { text: "js" + i, comment: "n" + ((i * 7) % 13) };
        }
        return;
      }
      if (input === "zzjsloop") {
        for (;;) {}
      }
      if (input !== "zzjsbench") return;
      const rounds = 20000;
      let sum = 0;
      const handOver = (function* () {
        for (;;) yield 1;
      })();
      const yieldNs = eachNs(rounds, () => { sum += handOver.next().value; });
      const errorNs = eachNs(rounds, () => {
        try { throw new Error("probe"); } catch { sum += 1; }
      });
      const loopNs = eachNs(rounds, (i) => { sum += i % 7; });
      const tableNs = eachNs(rounds, (i) => { const t = [i, i + 1]; sum += t.length; });
      const stringNs = eachNs(rounds, (i) => { sum += ("k" + i).length; });
      const libraryNs = eachNs(rounds, (i) => { sum += Math.floor(i / 3); });
      yield {
        text: "js-bench",
        comment: "yield-ns=" + yieldNs + " error-ns=" + errorNs +
          " loop-ns=" + loopNs + " table-ns=" + tableNs +
          " string-ns=" + stringNs + " library-ns=" + libraryNs +
          " kept=" + kept.length + " sum=" + (sum > 0 ? 1 : 0),
      };
    },
  };
}
