// メインスレッドから AI Worker を呼び出すためのラッパー。

export class CancelledError extends Error {
    constructor() {
        super("cancelled");
        this.name = "CancelledError";
    }
}

export class Engine {
    /**
     * @param {(status: {loading?: boolean, ready?: boolean, error?: string}) => void} onStatus
     */
    constructor(onStatus = () => {}) {
        this.onStatus = onStatus;
        this.seq = 0;
        this.pending = new Map();
        this.spawn();
    }

    spawn() {
        this.worker = new Worker(new URL("./ai_worker.mjs", import.meta.url), { type: "module" });
        this.worker.onmessage = (e) => {
            const msg = e.data;
            if (msg.type === "status") {
                this.onStatus(msg);
                return;
            }
            const p = this.pending.get(msg.id);
            if (!p) return;
            this.pending.delete(msg.id);
            if (msg.ok) p.resolve(msg.result);
            else p.reject(new Error(msg.error));
        };
        this.worker.onerror = (e) => {
            const error = e.message || "Worker error";
            this.onStatus({ error });
            this.rejectAll(new Error(error));
        };
    }

    get busy() {
        return this.pending.size > 0;
    }

    rejectAll(err) {
        for (const p of this.pending.values()) p.reject(err);
        this.pending.clear();
    }

    call(type, args = {}) {
        const id = ++this.seq;
        return new Promise((resolve, reject) => {
            this.pending.set(id, { resolve, reject });
            this.worker.postMessage({ id, type, ...args });
        });
    }

    /**
     * 実行中の探索を打ち切る。Wasm の探索は途中で止められないので、Worker ごと作り直す。
     * 評価データはブラウザのキャッシュから読み直される。
     */
    cancel() {
        if (!this.busy) return;
        this.worker.terminate();
        this.rejectAll(new CancelledError());
        this.spawn();
    }

    /**
     * 合法手を評価の良い順に返す。
     * options.bestOnly: 読み切りで最善手だけを正確に求める (ほかの手の値は正確ではない)。
     * options.probcut: 中盤探索で Multi-ProbCut を使う。
     * @returns {Promise<{exact: boolean, bestOnly: boolean, moves: {id: number, eval: number}[]}>}
     */
    search(board, depth, lastDepth, options = {}) {
        return this.call("search", { board: board.toString(), depth, lastDepth, options });
    }

    clearCache() {
        return this.call("clearCache");
    }

    stats() {
        return this.call("stats");
    }
}
