import { BitBoard } from "./bitboard.mjs";
import { HistoryManager } from "./history.mjs";
import { Engine, CancelledError } from "./engine.mjs";
import { cellIdToCoord, movesToKifu, parseKifu, KifuError } from "./kifu.mjs";
import { positionValue, addRecord, truncateRecords, formatValue, buildGraph } from "./evalgraph.mjs";
import init, { initialize } from "./bitreversi/pkg/bitreversi.js";

/*
    Cell IDs Map (bit position):
    63 62 61 60 59 58 57 56
    55 54 53 52 51 50 49 48
    ...
     7  6  5  4  3  2  1  0
*/

const BLACK = 1;
const WHITE = -1;
const STATE_NEXT = 0;
const STATE_PASS = 1;
const STATE_END = 2;

/**
 * 強さ。depth = 序盤・中盤の読みの深さ、last = AI が打つとき残りこのマス数から終盤を読み切る。
 * hintLast = ヒント・検討で全部の手の値を読み切る空きマス数 (省略すると last と同じ)。
 * AI が打つときは最善手だけを正確に読めばよいので速く、ヒントは全部の手を正確に読むので遅い。
 */
const LEVELS = [
    { label: "入門", depth: 1, last: 1 },
    { label: "初級", depth: 2, last: 2 },
    { label: "中級", depth: 4, last: 4 },
    { label: "上級", depth: 4, last: 12 },
    { label: "上級+", depth: 6, last: 12 },
    { label: "達人", depth: 6, last: 16 },
    { label: "達人+", depth: 8, last: 16 },
    { label: "最強", depth: 8, last: 20, hintLast: 18 },
];
const DEFAULT_LEVEL = 3;
/**
 * Multi-ProbCut は中盤の読みが PROBCUT_MIN_DEPTH 手以上の強さで使い、速くなった分で PROBCUT_EXTRA_DEPTH 手深く読む。
 * それより弱い強さは読みが浅く効果がないので使わない (強さの段階を変えないため、深さもそのまま)。
 */
const PROBCUT_MIN_DEPTH = 6;
const PROBCUT_EXTRA_DEPTH = 1;

/** AI が一瞬で打つと自分の手の反映が見えにくいので、最低これだけ待つ。 */
const MIN_AI_THINK_MS = 350;
const SETTINGS_KEY = "bitreversi.settings";

const bit = (id) => 1n << BigInt(id);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const colorName = (color) => (color === BLACK ? "黒" : "白");

const withTurn = (board, turn) => {
    const b = board.clone();
    b.turn = turn;
    return b;
};

const isInitialBoard = (board) => {
    const initial = new BitBoard();
    return board.black === initial.black && board.white === initial.white && board.turn === initial.turn;
};

const loadSettings = () => {
    try {
        return JSON.parse(localStorage.getItem(SETTINGS_KEY)) ?? {};
    } catch {
        return {};
    }
};

class Cell {
    constructor(id) {
        this.id = id;
        this.color = 0; // 1: 黒, -1: 白, 0: 空
        this.anim = ""; // "place" | "flip" | ""
        this.animKey = 0; // 変えると石の要素が作り直され、アニメーションが再生される
        this.legal = false;
        this.text = "";
        this.best = false;
        this.last = false;
    }
}

// 画面の並び順 (左上 = 63, 右下 = 0) で並べる。
const createCells = () => Array.from({ length: 64 }, (_, i) => new Cell(63 - i));

// Vue のリアクティブにしないもの。
let engine = null;
const history = new HistoryManager();
// 対局の流れを打ち切るための世代番号。リセットや「1手戻す」で増え、古い非同期処理は結果を捨てる。
let gen = 0;
let messageTimer = null;

const app = Vue.createApp({
    data() {
        const settings = loadSettings();
        const levelIndex = Number.isInteger(settings.levelIndex) && LEVELS[settings.levelIndex] ? settings.levelIndex : DEFAULT_LEVEL;
        return {
            cells: createCells(),
            board: new BitBoard(),
            startBoard: new BitBoard(),
            moves: [],
            mode: "game", // "game" | "analyze" | "edit"
            playerColor: settings.playerColor === WHITE ? WHITE : BLACK,
            levelIndex,
            levels: LEVELS,
            // 既定は使う (同じくらいの時間で 1 手深く読めて強い)。保存した設定で「使わない」を選んでいればそれに従う。
            probcut: settings.probcut !== false,

            wasmReady: false,
            fatalError: "",
            engineState: "loading", // "loading" | "ready" | "error"
            thinking: false,
            analyzing: false,
            passNotice: "",
            result: null,
            showResult: false,
            message: "",
            editDirty: false,

            showKifuInput: false,
            kifuInput: "",
            kifuError: "",

            // 評価値の推移。{ ply, value (黒視点), exact } の配列。新しい対局・棋譜読み込みで消す。
            evalRecords: [],
            showGraph: false,
        };
    },

    computed: {
        level() {
            return LEVELS[this.levelIndex];
        },
        /** この強さで Multi-ProbCut を使うか。 */
        useProbcut() {
            return this.levelUsesProbcut(this.level);
        },
        /** 中盤の読みの深さ (Multi-ProbCut を使うときは 1 手深く読む)。 */
        searchDepth() {
            return this.levelDepth(this.level);
        },
        blackCount() {
            return this.board.numOfBlack();
        },
        whiteCount() {
            return this.board.numOfWhite();
        },
        turnColor() {
            if (this.result || this.mode === "edit" || !this.wasmReady) return 0;
            return this.board.turn;
        },
        kifu() {
            return movesToKifu(this.moves);
        },
        statusText() {
            if (this.fatalError) return "エラー";
            if (!this.wasmReady) return "読み込み中…";
            if (this.mode === "edit") return "盤面編集中";
            if (this.result) return this.result.title;
            if (this.passNotice) return "パス";
            if (this.thinking) return "AIが考え中…";
            if (this.analyzing) return "評価値を計算中…";
            if (this.mode === "analyze") return `${colorName(this.board.turn)}の番（検討）`;
            return this.board.turn === this.playerColor ? "あなたの番" : "AIの番";
        },
        infoText() {
            if (this.fatalError) return this.fatalError;
            if (this.message) return this.message;
            if (this.engineState === "error") return "評価データを読み込めませんでした。ページを再読み込みしてください。";
            if (this.engineState === "loading") return "評価データを読み込み中…（その間も先に打てます）";
            return "";
        },
        /** グラフをどちらから見るか。対局ではあなた、検討では黒。 */
        graphPerspective() {
            return this.mode === "game" ? this.playerColor : BLACK;
        },
        graphLabels() {
            return this.mode === "game" ? { plus: "あなた有利", minus: "AI有利" } : { plus: "黒有利", minus: "白有利" };
        },
        canShowGraph() {
            return this.wasmReady && this.mode !== "edit";
        },
        /** 折りたたみの見出しに出す最新の評価値。 */
        latestEval() {
            const last = this.evalRecords[this.evalRecords.length - 1];
            if (!last) return null;
            const v = Math.round(last.value * this.graphPerspective);
            const side = v > 0 ? this.graphLabels.plus : v < 0 ? this.graphLabels.minus : "互角";
            return { text: formatValue(v), side, ply: last.ply, exact: last.exact };
        },
        graph() {
            // 閉じている間は計算しない
            if (!this.showGraph) return null;
            const empties = 64 - this.startBoard.numOfBlack() - this.startBoard.numOfWhite();
            return buildGraph(this.evalRecords, {
                perspective: this.graphPerspective,
                maxPly: empties,
                currentPly: this.moves.length,
            });
        },
        canHint() {
            return (
                this.wasmReady &&
                this.mode === "game" &&
                !this.result &&
                !this.thinking &&
                !this.analyzing &&
                !this.passNotice &&
                this.engineState !== "error" &&
                this.board.turn === this.playerColor
            );
        },
    },

    watch: {
        levelIndex() {
            this.saveSettings();
        },
        probcut() {
            this.saveSettings();
        },
    },

    async mounted() {
        engine = new Engine((status) => {
            if (status.ready) this.engineState = "ready";
            else if (status.error) this.engineState = "error";
            else if (status.loading && this.engineState !== "ready") this.engineState = "loading";
        });

        try {
            await init();
            initialize();
            this.wasmReady = true;
        } catch (e) {
            console.error("Initialization failed:", e);
            this.fatalError = "初期化に失敗しました。ページを再読み込みしてください。";
            return;
        }

        const params = new URLSearchParams(location.search);
        if (params.has("kifu") || params.has("pos")) {
            this.loadKifu(params.get("kifu") ?? "", params.get("pos"));
            if (this.kifuError) {
                this.showKifuInput = true;
                this.kifuInput = params.get("kifu") ?? "";
                this.newGame();
            }
            return;
        }
        this.render();
        this.advance();
    },

    methods: {
        levelUsesProbcut(level) {
            return this.probcut && level.depth >= PROBCUT_MIN_DEPTH;
        },
        levelDepth(level) {
            return level.depth + (this.levelUsesProbcut(level) ? PROBCUT_EXTRA_DEPTH : 0);
        },
        coord(id) {
            return cellIdToCoord(id);
        },
        getCell(id) {
            return this.cells[63 - id];
        },
        saveSettings() {
            try {
                const settings = { levelIndex: this.levelIndex, playerColor: this.playerColor, probcut: this.probcut };
                localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
            } catch {
                // localStorage が使えない環境では保存しない
            }
        },
        showMessage(text, ms = 2500) {
            this.message = text;
            clearTimeout(messageTimer);
            messageTimer = setTimeout(() => (this.message = ""), ms);
        },

        /** 盤面を画面に反映する。animate のときは prev との差分で石を置く/返すアニメーションを付ける。 */
        render({ animate = false, prev = null } = {}) {
            this.syncEvalRecords();
            const showLegal =
                this.wasmReady &&
                !this.result &&
                !this.passNotice &&
                (this.mode === "analyze" || (this.mode === "game" && this.board.turn === this.playerColor && !this.thinking));
            const legal = showLegal ? this.board.getLegalMove() : 0n;
            const { black, white } = this.board;

            for (let id = 0; id < 64; id++) {
                const cell = this.getCell(id);
                const b = bit(id);
                const color = black & b ? BLACK : white & b ? WHITE : 0;
                if (animate && prev && color !== 0) {
                    const prevColor = prev.black & b ? BLACK : prev.white & b ? WHITE : 0;
                    if (prevColor !== color) {
                        cell.anim = prevColor === 0 ? "place" : "flip";
                        cell.animKey += 1;
                    }
                } else if (cell.color !== color) {
                    // アニメーションなしで色が変わるとき (1手戻す等) はクラスを外す。残すとアニメーション名が
                    // 変わって再生されてしまう。色が同じならクラスはそのままでよい (再生は一度きり)。
                    cell.anim = "";
                }
                cell.color = color;
                cell.legal = (legal & b) !== 0n;
                cell.text = "";
                cell.best = false;
                cell.last = id === this.board.last_move;
            }
        },

        /** 今の手数より先の評価値の記録を捨てる (1手戻した後など)。 */
        syncEvalRecords() {
            const kept = truncateRecords(this.evalRecords, this.moves.length);
            if (kept !== this.evalRecords) this.evalRecords = kept;
        },

        /** 今の局面の探索結果を評価値の推移に記録する。 */
        recordEval(res) {
            if (this.mode === "edit") return;
            const value = positionValue(res, this.board.turn);
            if (value === null) return;
            this.evalRecords = addRecord(this.evalRecords, { ply: this.moves.length, value, exact: !!res.exact });
        },

        toggleGraph() {
            this.showGraph = !this.showGraph;
        },

        /** 評価値を各マスに表示する。最善手を強調する。 */
        showEvaluations(result) {
            const best = Math.max(...result.moves.map((m) => m.eval));
            for (const m of result.moves) {
                const cell = this.getCell(m.id);
                cell.text = m.eval > 0 ? `+${m.eval}` : String(m.eval);
                cell.best = m.eval === best;
            }
        },

        pushHistory() {
            history.push({ board: this.board.clone(), moves: [...this.moves], startBoard: this.startBoard.clone() });
        },

        /** 実行中の AI 探索・評価を打ち切る。 */
        cancelWork() {
            gen += 1;
            if (engine) engine.cancel();
            this.thinking = false;
            this.analyzing = false;
            this.passNotice = "";
        },

        handleEngineError(err) {
            if (err instanceof CancelledError) return;
            console.error(err);
            this.showMessage("AI の計算でエラーが発生しました", 5000);
        },

        play(id) {
            const prev = this.board;
            const next = prev.putStone(bit(id));
            next.last_move = id;
            this.board = next;
            this.moves.push(id);
            this.render({ animate: true, prev });
        },

        /** 対局を進める。AI の手番なら AI に打たせ、人間の入力が必要になったら戻る。 */
        async advance() {
            const myGen = gen;
            this.passNotice = "";
            while (myGen === gen) {
                if (this.mode === "edit") {
                    this.render();
                    return;
                }
                const state = this.board.getState();

                if (state === STATE_END) {
                    this.finishGame();
                    return;
                }

                if (state === STATE_PASS) {
                    const passer = this.board.turn;
                    if (this.mode === "game" && passer === this.playerColor) {
                        this.passNotice = "打てる場所がないのでパスです（タップして続ける）";
                        this.render();
                        return;
                    }
                    this.showMessage(this.mode === "game" ? "AIはパスしました" : `${colorName(passer)}はパスです`);
                    this.board = withTurn(this.board, -passer);
                    continue;
                }

                if (state !== STATE_NEXT) throw new Error(`Invalid board state: ${state}`);

                if (this.mode === "game" && this.board.turn !== this.playerColor) {
                    this.thinking = true;
                    this.render();
                    const started = performance.now();
                    let res;
                    try {
                        res = await engine.search(this.board, this.searchDepth, this.level.last, {
                            bestOnly: true,
                            probcut: this.useProbcut,
                        });
                        const wait = MIN_AI_THINK_MS - (performance.now() - started);
                        if (wait > 0) await sleep(wait);
                    } catch (err) {
                        if (myGen === gen) {
                            this.thinking = false;
                            this.render();
                            this.handleEngineError(err);
                        }
                        return;
                    }
                    if (myGen !== gen) return;
                    this.thinking = false;
                    this.recordEval(res);
                    this.play(res.moves[0].id);
                    continue;
                }

                // 人間の手番 (対局) または検討モード
                this.render();
                if (this.mode === "analyze") await this.evaluate(myGen);
                return;
            }
        },

        async evaluate(myGen) {
            this.analyzing = true;
            try {
                const res = await engine.search(this.board, this.searchDepth, this.level.hintLast ?? this.level.last, {
                    probcut: this.useProbcut,
                });
                if (myGen === gen) {
                    this.recordEval(res);
                    this.showEvaluations(res);
                }
            } catch (err) {
                if (myGen === gen) this.handleEngineError(err);
            } finally {
                if (myGen === gen) this.analyzing = false;
            }
        },

        finishGame() {
            const b = this.board.numOfBlack();
            const w = this.board.numOfWhite();
            let title;
            if (b === w) title = "引き分け";
            else if (this.mode === "game") title = (b > w ? BLACK : WHITE) === this.playerColor ? "あなたの勝ち！" : "AIの勝ち";
            else title = b > w ? "黒の勝ち" : "白の勝ち";
            this.result = { title, detail: `黒 ${b} − 白 ${w}` };
            this.showResult = true;
            this.render();
        },

        // ---- 盤面操作 ----

        onCellClick(id) {
            if (!this.wasmReady) return;
            if (this.mode === "edit") {
                this.editCell(id);
                return;
            }
            if (this.result || this.passNotice) return;
            if (this.mode === "game" && (this.thinking || this.board.turn !== this.playerColor)) return;
            if ((this.board.getLegalMove() & bit(id)) === 0n) return;

            this.cancelWork(); // ヒント・検討の計算中なら打ち切る
            this.pushHistory();
            this.play(id);
            this.advance();
        },

        onPassContinue() {
            if (!this.passNotice) return;
            this.passNotice = "";
            this.board = withTurn(this.board, -this.board.turn);
            this.advance();
        },

        async hint() {
            if (!this.canHint) return;
            const myGen = gen;
            await this.evaluate(myGen);
        },

        newGame() {
            this.cancelWork();
            history.clear();
            this.result = null;
            this.showResult = false;
            this.board = new BitBoard();
            this.startBoard = new BitBoard();
            this.moves = [];
            this.evalRecords = [];
            this.editDirty = false;
            this.mode = "game";
            this.render();
            this.advance();
        },

        undo() {
            if (!this.wasmReady) return;
            const snap = history.pop();
            if (!snap) {
                this.showMessage("これ以上戻せません");
                return;
            }
            this.cancelWork();
            this.result = null;
            this.showResult = false;
            this.board = snap.board.clone();
            this.moves = [...snap.moves];
            this.startBoard = snap.startBoard.clone();
            this.render();
            this.advance();
        },

        setPlayerColor(color) {
            this.playerColor = color === WHITE ? WHITE : BLACK;
            this.saveSettings();
            if (this.mode === "game" && !this.result) {
                this.cancelWork();
                this.advance();
            }
        },

        setMode(mode) {
            if (mode === this.mode) return;
            this.cancelWork();
            if (this.mode === "edit") this.leaveEdit();
            this.mode = mode;
            this.result = null;
            this.showResult = false;
            this.advance();
        },

        // ---- 盤面編集 ----

        editCell(id) {
            this.pushHistory();
            const b = bit(id);
            const next = this.board.clone();
            if (next.black & b) {
                next.black ^= b;
                next.white |= b;
            } else if (next.white & b) {
                next.white ^= b;
            } else {
                next.black |= b;
            }
            next.last_move = -1;
            this.board = next;
            this.editDirty = true;
            this.render();
        },

        editSetBoard(board) {
            this.pushHistory();
            board.last_move = -1;
            this.board = board;
            this.editDirty = true;
            this.render();
        },

        editReset() {
            this.editSetBoard(new BitBoard());
        },

        editClear() {
            const empty = new BitBoard();
            empty.black = 0n;
            empty.white = 0n;
            this.editSetBoard(empty);
        },

        /** 編集を終える。盤面を変えていたら、その盤面を棋譜の開始局面にする。 */
        leaveEdit() {
            if (this.editDirty) {
                this.startBoard = this.board.clone();
                this.startBoard.last_move = -1;
                this.moves = [];
                this.evalRecords = [];
                this.editDirty = false;
            }
        },

        startFromEdit(turn) {
            this.cancelWork();
            this.board = withTurn(this.board, turn);
            this.editDirty = true;
            this.leaveEdit();
            this.mode = "game";
            this.result = null;
            this.showResult = false;
            this.advance();
        },

        // ---- 棋譜 ----

        shareUrl() {
            const params = new URLSearchParams();
            params.set("kifu", this.kifu);
            if (!isInitialBoard(this.startBoard)) params.set("pos", this.startBoard.toString());
            return `${location.origin}${location.pathname}?${params}`;
        },

        async copyText(text, done) {
            try {
                await navigator.clipboard.writeText(text);
                this.showMessage(done);
            } catch {
                window.prompt("コピーしてください", text);
            }
        },

        copyKifu() {
            this.copyText(this.kifu, "棋譜をコピーしました");
        },

        copyShareUrl() {
            this.copyText(this.shareUrl(), "共有リンクをコピーしました");
        },

        toggleKifuInput() {
            this.showKifuInput = !this.showKifuInput;
            this.kifuError = "";
        },

        loadKifuFromInput() {
            this.loadKifu(this.kifuInput, null);
        },

        /** 棋譜を読み込み、最後の局面を検討モードで開く。「1手戻す」で1手ずつ戻れる。 */
        loadKifu(text, pos) {
            this.kifuError = "";
            let start = new BitBoard();
            if (pos) {
                if (!/^[0-9a-f]{1,16},[0-9a-f]{1,16},-?1$/i.test(pos)) {
                    this.kifuError = "開始局面 (pos) の形式が正しくありません";
                    return;
                }
                start = new BitBoard(pos.toLowerCase());
                if ((start.black & start.white) !== 0n) {
                    this.kifuError = "開始局面 (pos) の形式が正しくありません";
                    return;
                }
            }

            let parsed;
            try {
                parsed = parseKifu(text, start);
            } catch (err) {
                if (!(err instanceof KifuError)) throw err;
                this.kifuError = err.message;
                return;
            }

            this.cancelWork();
            history.clear();
            parsed.boards.forEach((board, i) => {
                history.push({ board: board.clone(), moves: parsed.moves.slice(0, i), startBoard: start.clone() });
            });
            this.startBoard = start;
            this.board = parsed.finalBoard;
            this.moves = parsed.moves;
            this.evalRecords = [];
            this.result = null;
            this.showResult = false;
            this.editDirty = false;
            this.mode = "analyze";
            this.showKifuInput = false;
            this.render();
            this.showMessage(`棋譜を読み込みました（${parsed.moves.length}手）。検討モードで開いています`, 4000);
            this.advance();
        },

        // ---- その他 ----

        async clearCache() {
            try {
                const size = await engine.clearCache();
                this.showMessage(`探索キャッシュを消去しました（${size}件）`);
            } catch (err) {
                this.handleEngineError(err);
            }
        },

        async showStats() {
            try {
                const stats = await engine.stats();
                this.showMessage(`強さ: ${this.level.label}（${this.searchDepth}/${this.level.last}${this.useProbcut ? "・ProbCut" : ""}） ${stats}`, 8000);
            } catch (err) {
                this.handleEngineError(err);
            }
        },
    },
});

const vm = app.mount("#app");

// デバッグ用
window.app = vm;
window.BitBoard = BitBoard;
