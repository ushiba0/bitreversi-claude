// 棋譜変換のテスト。Wasm のビルド後に `node --test tests/` で実行する。
import { test, before } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { initSync } from "../bitreversi/pkg/bitreversi.js";
import { BitBoard } from "../bitboard.mjs";
import { cellIdToCoord, coordToCellId, movesToKifu, parseKifu, KifuError } from "../kifu.mjs";

before(() => {
    initSync({ module: readFileSync(new URL("../bitreversi/pkg/bitreversi_bg.wasm", import.meta.url)) });
});

test("coordinates round-trip for every square", () => {
    for (let id = 0; id < 64; id++) {
        assert.equal(coordToCellId(cellIdToCoord(id)), id);
    }
    assert.equal(cellIdToCoord(63), "a1");
    assert.equal(cellIdToCoord(0), "h8");
});

test("first moves match the standard notation", () => {
    const legal = new BitBoard().getLegalMove();
    const coords = [];
    for (let id = 0; id < 64; id++) {
        if (legal & (1n << BigInt(id))) coords.push(cellIdToCoord(id));
    }
    assert.deepEqual(coords.sort(), ["c4", "d3", "e6", "f5"]);
});

test("parses a kifu and reproduces it", () => {
    const text = "f5d6c3d3c4f4f6f3e6e7";
    const { moves, boards, finalBoard } = parseKifu(text);
    assert.equal(moves.length, 10);
    assert.equal(boards.length, 10);
    assert.equal(movesToKifu(moves), text);
    assert.equal(finalBoard.numOfStones(), 14);
});

test("accepts upper case and spaces", () => {
    assert.equal(parseKifu("F5 D6\nC3").moves.length, 3);
});

test("rejects illegal moves with their position", () => {
    assert.throws(() => parseKifu("f5f5"), (err) => err instanceof KifuError && err.index === 1);
    assert.throws(() => parseKifu("z9"), KifuError);
});

test("passes automatically when the side to move has no legal move", () => {
    // 黒 a1 のみ / 白 b1, c1 の局面: 白番だが白は打てないので黒番になる
    const start = new BitBoard();
    start.black = 1n << 63n;
    start.white = (1n << 62n) | (1n << 61n);
    start.turn = -1;
    const { moves, finalBoard } = parseKifu("d1", start);
    assert.equal(moves.length, 1);
    assert.equal(finalBoard.numOfBlack(), 4);
});
