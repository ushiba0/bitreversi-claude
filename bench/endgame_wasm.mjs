// 終盤読み切りのベンチマーク (Wasm)。アプリの Worker と同じ関数
// (expand_children_orderby_mtdf_wrapper) を Node.js で呼んで時間を測る。
//
//   cd bitreversi && wasm-pack build --target web --release && cd ..
//   node bench/endgame_wasm.mjs        # 全局面
//   node bench/endgame_wasm.mjs 18     # 空き 18 以下だけ
//   node bench/endgame_wasm.mjs 22 --best   # AI が打つときの読み切り (最善手だけを正確に読む)
//   node bench/endgame_wasm.mjs 24 --best --file=bench/endgame_play_positions.txt   # 局面を変える
//
// 局面は bench/endgame_positions.txt。各局面の前にキャッシュを空にする。
import { readFileSync } from "node:fs";
import init, {
    clear_btree,
    expand_children_orderby_mtdf_wrapper,
    expand_children_orderby_solve_best_wrapper,
    import_weight,
} from "../bitreversi/pkg/bitreversi.js";

const root = new URL("../", import.meta.url);
const args = process.argv.slice(2);
const bestOnly = args.includes("--best");
const maxEmpties = Number(args.find((a) => !a.startsWith("--")) ?? 64);
const file = args.find((a) => a.startsWith("--file="))?.slice(7) ?? "bench/endgame_positions.txt";
const solve = bestOnly ? expand_children_orderby_solve_best_wrapper : expand_children_orderby_mtdf_wrapper;

await init({ module_or_path: readFileSync(new URL("bitreversi/pkg/bitreversi_bg.wasm", root)) });
import_weight(readFileSync(new URL("weight_data.txt", root), "utf8"));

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

console.log("| 局面 | 空き | 時間 (ms) | ノード数 | 評価値 (手:値) |");
console.log("| --- | ---: | ---: | ---: | --- |");
let totalMs = 0;
let totalNodes = 0;
const byEmpties = {};
for (const line of readFileSync(new URL(file, root), "utf8").split("\n")) {
    if (!line.trim() || line.startsWith("#")) continue;
    const [name, board] = line.trim().split(" ");
    const [black, white] = board.split(",");
    const empties = 64 - popcount(BigInt(`0x${black}`) | BigInt(`0x${white}`));
    if (empties > maxEmpties) continue;

    clear_btree();
    const start = performance.now();
    const [json, logs] = capture(() => solve(board));
    const ms = performance.now() - start;
    const nodes = Number(logs.join(" ").match(/"Read": "(\d+) nodes"/)[1]);
    const evals = JSON.parse(json)
        .sort((a, b) => b.eval - a.eval || a.last_move - b.last_move)
        .map((c) => `${cell(c.last_move)}:${c.eval}`);
    console.log(`| ${name} | ${empties} | ${ms.toFixed(1)} | ${nodes} | ${evals.join(" ")} |`);
    totalMs += ms;
    totalNodes += nodes;
    (byEmpties[empties] ??= []).push(ms);
}
console.log(`| 合計 | | ${totalMs.toFixed(1)} | ${totalNodes} | |`);
console.log();
console.log("| 空き | 局面数 | 平均 (ms) | 9 割の局面が収まる時間 (ms) | 最大 (ms) |");
console.log("| ---: | ---: | ---: | ---: | ---: |");
for (const [empties, list] of Object.entries(byEmpties)) {
    const sorted = [...list].sort((a, b) => a - b);
    const mean = list.reduce((a, b) => a + b, 0) / list.length;
    const p90 = sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.9) - 1)];
    console.log(`| ${empties} | ${list.length} | ${mean.toFixed(0)} | ${p90.toFixed(0)} | ${sorted.at(-1).toFixed(0)} |`);
}
