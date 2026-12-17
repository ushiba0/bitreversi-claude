// AI の探索を担当する Web Worker。
// 重い探索をメインスレッドから切り離し、思考中も画面が固まらないようにする。
// 評価関数の重みと探索キャッシュ (BTree) はこの Worker の中だけに存在する。
import init, {
    initialize,
    clear_btree,
    print_stats,
    expand_children_orderby_eval_wrapper,
    expand_children_orderby_mtdf_wrapper,
    expand_children_orderby_solve_best_wrapper,
    set_probcut,
} from "./bitreversi/pkg/bitreversi.js";
import { loadWeightData } from "./eval.mjs";

const postStatus = (status) => self.postMessage({ type: "status", ...status });

const ready = (async () => {
    postStatus({ loading: true });
    await init();
    initialize();
    await loadWeightData();
    postStatus({ ready: true });
})();
ready.catch((err) => postStatus({ error: String(err) }));

const popcount = (x) => {
    let n = 0;
    while (x) {
        x &= x - 1n;
        n += 1;
    }
    return n;
};

// "black,white,turn" 形式の盤面文字列から空きマス数を求める。
const countEmpties = (boardStr) => {
    const [black, white] = boardStr.split(",");
    return 64 - popcount(BigInt(`0x${black}`) | BigInt(`0x${white}`));
};

// 1 bit だけ立った u64 (JSON では Number) をマス番号 (0-63) に変換する。
const bitToCellId = (bit) => BigInt(bit).toString(2).length - 1;

/**
 * 盤面の全合法手を評価し、良い順に並べて返す。
 * 空きマスが lastDepth 以下なら終盤読み切り、それ以外は depth 手読み。
 * - bestOnly: 読み切りで最善手だけを正確に求める (AI が打つとき)。ほかの手の値は正確ではない
 * - probcut: 中盤探索で Multi-ProbCut を使う
 */
const search = (boardStr, depth, lastDepth, { bestOnly = false, probcut = false } = {}) => {
    const empties = countEmpties(boardStr);
    const exact = empties <= lastDepth;
    set_probcut(probcut);
    let json;
    if (!exact) json = expand_children_orderby_eval_wrapper(boardStr, depth);
    else if (bestOnly) json = expand_children_orderby_solve_best_wrapper(boardStr);
    else json = expand_children_orderby_mtdf_wrapper(boardStr);
    const children = JSON.parse(json);
    return {
        exact,
        bestOnly: exact && bestOnly,
        moves: children.map((child) => ({ id: bitToCellId(child.last_move), eval: child.eval })),
    };
};

self.onmessage = async (e) => {
    const { id, type } = e.data;
    try {
        await ready;
        let result;
        switch (type) {
            case "search":
                result = search(e.data.board, e.data.depth, e.data.lastDepth, e.data.options);
                break;
            case "clearCache":
                result = clear_btree();
                break;
            case "stats":
                result = print_stats();
                break;
            default:
                throw new Error(`Unknown request: ${type}`);
        }
        self.postMessage({ id, ok: true, result });
    } catch (err) {
        self.postMessage({ id, ok: false, error: String(err) });
    }
};
