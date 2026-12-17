// 中盤探索のベンチマーク (Wasm)。アプリの Worker と同じ関数
// (expand_children_orderby_eval_wrapper) を Node.js で呼んで時間を測る。
//
//   cd bitreversi && wasm-pack build --target web --release && cd ..
//   node bench/midgame_wasm.mjs          # 深さ 4, 6, 8
//   node bench/midgame_wasm.mjs 6 8      # 深さを指定
//   node bench/midgame_wasm.mjs 8 --probcut   # Multi-ProbCut を使う
//
// 局面は bench/midgame_positions.txt。各局面・各深さの前にキャッシュを空にする。
// 表の形はネイティブ版 (bitreversi/examples/midgame_bench.rs) と同じ。
import { readFileSync } from "node:fs";
import init, {
    clear_btree,
    expand_children_orderby_eval_wrapper,
    import_weight,
    set_probcut,
} from "../bitreversi/pkg/bitreversi.js";

const root = new URL("../", import.meta.url);
const args = process.argv.slice(2);
const numbers = args.filter((a) => !a.startsWith("--")).map(Number);
const depths = numbers.length > 0 ? numbers : [4, 6, 8];

await init({ module_or_path: readFileSync(new URL("bitreversi/pkg/bitreversi_bg.wasm", root)) });
import_weight(readFileSync(new URL("weight_data.txt", root), "utf8"));
set_probcut(args.includes("--probcut"));

const popcount = (x) => {
    let n = 0;
    for (; x; x &= x - 1n) n += 1;
    return n;
};

const cell = (bit) => {
    const i = 63 - (BigInt(bit).toString(2).length - 1);
    return `${"abcdefgh"[i % 8]}${Math.floor(i / 8) + 1}`;
};

// Wasm 側は探索のたびに統計を console.log に出すので、その間だけ出力を拾う。
const capture = (fn) => {
    const log = console.log;
    const lines = [];
    console.log = (...args) => lines.push(args.join(" "));
    try {
        return [fn(), lines];
    } finally {
        console.log = log;
    }
};

const positions = readFileSync(new URL("bench/midgame_positions.txt", root), "utf8")
    .split("\n")
    .filter((line) => line.trim() && !line.startsWith("#"))
    .map((line) => line.trim().split(" "));

for (const depth of depths) {
    console.log(`### 深さ ${depth}\n`);
    console.log("| 局面 | 空き | 時間 (ms) | ノード数 | 最善手:評価値 | 全手の評価値 |");
    console.log("| --- | ---: | ---: | ---: | --- | --- |");
    let totalMs = 0;
    let totalNodes = 0;
    for (const [name, board] of positions) {
        const [black, white] = board.split(",");
        const empties = 64 - popcount(BigInt(`0x${black}`) | BigInt(`0x${white}`));

        clear_btree();
        const start = performance.now();
        const [json, logs] = capture(() => expand_children_orderby_eval_wrapper(board, depth));
        const ms = performance.now() - start;
        const nodes = Number(logs.join(" ").match(/"Read": "(\d+) nodes"/)[1]);
        // 評価値の高い順、同点はマス名 (a1, b1, ...) の順。
        const evals = JSON.parse(json)
            .sort((a, b) => b.eval - a.eval || Math.sign(b.last_move - a.last_move))
            .map((c) => `${cell(c.last_move)}:${c.eval}`);
        console.log(`| ${name} | ${empties} | ${ms.toFixed(1)} | ${nodes} | ${evals[0]} | ${evals.join(" ")} |`);
        totalMs += ms;
        totalNodes += nodes;
    }
    console.log(`| 合計 | | ${totalMs.toFixed(1)} | ${totalNodes} | | |\n`);
}
