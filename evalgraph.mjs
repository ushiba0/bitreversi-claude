// 評価値の推移グラフ用のデータ処理と描画計算。
// 画面に依存しない純粋な関数だけを置き、tests/evalgraph.test.mjs でテストする。
//
// 記録 (record) = { ply: 何手目の局面か (棋譜の手数), value: 黒から見た評価値, exact: 終盤読み切りの値か }
// 評価値は AI の探索結果そのもの (正なら黒有利)。読み切りの値は最終的な石差。

/** グラフの縦軸の上限の候補。値の大きさに合わせて一番小さいものを選ぶ。 */
const Y_STEPS = [8, 16, 32, 64];

/**
 * 探索結果 (手番側から見た各合法手の評価) から、その局面の黒視点の評価値を求める。
 * @param {{moves: {eval: number}[]}} result
 * @param {number} turn 1: 黒番, -1: 白番
 * @returns {number | null} 合法手がなければ null
 */
export const positionValue = (result, turn) => {
    if (!result || !result.moves || result.moves.length === 0) return null;
    const best = Math.max(...result.moves.map((m) => m.eval));
    return turn === -1 ? -best : best;
};

/** ply の記録を追加する (同じ ply の記録があれば置き換える)。ply 順に並べた新しい配列を返す。 */
export const addRecord = (records, record) => {
    const rest = records.filter((r) => r.ply !== record.ply);
    rest.push(record);
    rest.sort((a, b) => a.ply - b.ply);
    return rest;
};

/** 現在の手数より先の記録を捨てる (「1手戻す」の後など)。変化がなければ同じ配列を返す。 */
export const truncateRecords = (records, maxPly) => {
    if (records.every((r) => r.ply <= maxPly)) return records;
    return records.filter((r) => r.ply <= maxPly);
};

/** 評価値の表示用文字列 (+6, -3, 0)。 */
export const formatValue = (v) => {
    const n = Math.round(v);
    return n > 0 ? `+${n}` : String(n);
};

const niceYMax = (records, perspective) => {
    const maxAbs = Math.max(0, ...records.map((r) => Math.abs(r.value * perspective)));
    return Y_STEPS.find((s) => maxAbs <= s) ?? Y_STEPS[Y_STEPS.length - 1];
};

const round1 = (x) => Math.round(x * 10) / 10;

/**
 * SVG で描くための座標を計算する。
 * @param {object[]} records 記録 (ply 順)
 * @param {object} opts
 * @param {number} opts.perspective 1: 黒から見る, -1: 白から見る
 * @param {number} opts.maxPly 横軸の右端 (開始局面の空きマス数)
 * @param {number} opts.currentPly 今の局面の手数 (縦線を引く)
 * @param {number} [opts.width] viewBox の幅
 * @param {number} [opts.height] viewBox の高さ
 */
export const buildGraph = (records, { perspective, maxPly, currentPly, width = 320, height = 140 }) => {
    const pad = { left: 26, right: 8, top: 8, bottom: 18 };
    const plotW = width - pad.left - pad.right;
    const plotH = height - pad.top - pad.bottom;
    const xMax = Math.max(1, maxPly, currentPly, ...records.map((r) => r.ply));
    const yMax = niceYMax(records, perspective);

    const x = (ply) => round1(pad.left + (plotW * ply) / xMax);
    // 値は ±yMax の範囲に収める (読み切りで大差になっても枠からはみ出さない)
    const y = (v) => round1(pad.top + (plotH * (yMax - Math.max(-yMax, Math.min(yMax, v)))) / (2 * yMax));
    const zeroY = y(0);

    const points = records.map((r) => {
        const v = r.value * perspective;
        return { ply: r.ply, value: v, exact: r.exact, x: x(r.ply), y: y(v) };
    });

    const line = points.map((p) => `${p.x},${p.y}`).join(" ");
    // 折れ線と 0 の線で囲む面。上半分と下半分で色を分けて塗る。
    const area =
        points.length >= 2
            ? `${points[0].x},${zeroY} ${line} ${points[points.length - 1].x},${zeroY}`
            : "";

    // 横軸の目盛り: 10 手ごと
    const xTicks = [];
    for (let ply = 0; ply <= xMax; ply += 10) xTicks.push({ ply, x: x(ply) });

    const yTicks = [yMax, yMax / 2, 0, -yMax / 2, -yMax].map((v) => ({ value: v, label: formatValue(v), y: y(v) }));

    return {
        width,
        height,
        plot: { left: pad.left, top: pad.top, right: width - pad.right, bottom: height - pad.bottom, width: plotW, height: plotH },
        zeroY,
        yMax,
        points,
        line,
        area,
        xTicks,
        yTicks,
        currentX: x(Math.min(currentPly, xMax)),
    };
};
