// Worker から呼ぶ探索関数 (Wasm) のテスト。Wasm のビルド後に `node --test tests/*.test.mjs` で実行する。
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
    initSync,
    import_weight,
    clear_btree,
    set_probcut,
    expand_children_orderby_eval_wrapper,
    expand_children_orderby_mtdf_wrapper,
    expand_children_orderby_solve_best_wrapper,
} from "../bitreversi/pkg/bitreversi.js";

const root = new URL("../", import.meta.url);
const quiet = (fn) => {
    const log = console.log;
    console.log = () => {};
    try {
        return fn();
    } finally {
        console.log = log;
    }
};

before(() => {
    initSync({ module: readFileSync(new URL("bitreversi/pkg/bitreversi_bg.wasm", root)) });
    import_weight(readFileSync(new URL("weight_data.txt", root), "utf8"));
});

after(() => set_probcut(false));

const positions = (file) =>
    readFileSync(new URL(file, root), "utf8")
        .split("\n")
        .filter((l) => l.trim() && !l.startsWith("#"))
        .map((l) => l.trim().split(" ")[1]);

test("AI が打つときの読み切りは、全部の手を読み切ったときと同じ値の手を先頭に返す", () => {
    for (const board of positions("bench/endgame_positions.txt").slice(0, 8)) {
        clear_btree();
        const all = JSON.parse(quiet(() => expand_children_orderby_mtdf_wrapper(board)));
        clear_btree();
        const best = JSON.parse(quiet(() => expand_children_orderby_solve_best_wrapper(board)));
        assert.equal(best.length, all.length);
        const max = Math.max(...all.map((c) => c.eval));
        assert.equal(best[0].eval, max, board);
        assert.equal(all.find((c) => c.last_move === best[0].last_move).eval, max, board);
        assert.ok(best.slice(1).every((c) => c.eval < max), board);
    }
});

test("Multi-ProbCut を切り替えても全合法手の評価を返す", () => {
    for (const board of positions("bench/midgame_positions.txt").slice(0, 6)) {
        clear_btree();
        set_probcut(false);
        const off = JSON.parse(quiet(() => expand_children_orderby_eval_wrapper(board, 4)));
        set_probcut(true);
        const on = JSON.parse(quiet(() => expand_children_orderby_eval_wrapper(board, 4)));
        assert.deepEqual(on.map((c) => c.last_move).sort(), off.map((c) => c.last_move).sort(), board);
    }
    set_probcut(false);
});
