// 評価値グラフのデータ処理のテスト。`node --test tests/` で実行する。
import { test } from "node:test";
import assert from "node:assert/strict";
import { positionValue, addRecord, truncateRecords, formatValue, buildGraph } from "../evalgraph.mjs";

test("positionValue takes the best move and converts to black's view", () => {
    const res = { moves: [{ id: 1, eval: 4 }, { id: 2, eval: -2 }, { id: 3, eval: 7 }] };
    assert.equal(positionValue(res, 1), 7);
    assert.equal(positionValue(res, -1), -7);
    assert.equal(positionValue({ moves: [] }, 1), null);
    assert.equal(positionValue(null, 1), null);
});

test("addRecord keeps records sorted and replaces the same ply", () => {
    let r = [];
    r = addRecord(r, { ply: 3, value: 2, exact: false });
    r = addRecord(r, { ply: 1, value: -1, exact: false });
    r = addRecord(r, { ply: 5, value: 4, exact: false });
    r = addRecord(r, { ply: 3, value: 6, exact: true });
    assert.deepEqual(
        r.map((x) => [x.ply, x.value, x.exact]),
        [
            [1, -1, false],
            [3, 6, true],
            [5, 4, false],
        ],
    );
});

test("truncateRecords drops later plies and returns the same array when unchanged", () => {
    const r = [
        { ply: 1, value: 0 },
        { ply: 3, value: 1 },
        { ply: 5, value: 2 },
    ];
    assert.equal(truncateRecords(r, 5), r);
    assert.deepEqual(
        truncateRecords(r, 3).map((x) => x.ply),
        [1, 3],
    );
    assert.deepEqual(truncateRecords(r, 0), []);
});

test("formatValue rounds and adds a plus sign", () => {
    assert.equal(formatValue(3.4), "+3");
    assert.equal(formatValue(-2.6), "-3");
    assert.equal(formatValue(0), "0");
});

test("buildGraph maps values into the plot and flips for white's view", () => {
    const records = [
        { ply: 0, value: 0, exact: false },
        { ply: 30, value: 8, exact: false },
        { ply: 60, value: -8, exact: true },
    ];
    const g = buildGraph(records, { perspective: 1, maxPly: 60, currentPly: 30, width: 320, height: 140 });
    assert.equal(g.yMax, 8);
    const [a, b, c] = g.points;
    assert.equal(a.x, g.plot.left);
    assert.equal(c.x, g.plot.right);
    assert.equal(a.y, g.zeroY);
    assert.equal(b.y, g.plot.top); // +8 は一番上
    assert.equal(c.y, g.plot.bottom); // -8 は一番下
    assert.equal(g.currentX, b.x);
    assert.equal(g.xTicks.length, 7); // 0, 10, ..., 60
    assert.ok(g.area.startsWith(`${a.x},${g.zeroY} `));

    const w = buildGraph(records, { perspective: -1, maxPly: 60, currentPly: 30 });
    assert.equal(w.points[1].y, w.plot.bottom);
    assert.equal(w.points[1].value, -8);
});

test("buildGraph picks a y range that fits and clamps big values", () => {
    const g = buildGraph([{ ply: 10, value: 20, exact: false }], { perspective: 1, maxPly: 60, currentPly: 10 });
    assert.equal(g.yMax, 32);
    assert.equal(g.area, ""); // 1 点だけなら面は描かない

    const big = buildGraph([{ ply: 50, value: -200, exact: true }], { perspective: 1, maxPly: 60, currentPly: 50 });
    assert.equal(big.yMax, 64);
    assert.equal(big.points[0].y, big.plot.bottom);

    const empty = buildGraph([], { perspective: 1, maxPly: 60, currentPly: 0 });
    assert.equal(empty.points.length, 0);
    assert.equal(empty.line, "");
    assert.equal(empty.yMax, 8);
});
