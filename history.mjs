/**
 * 「1手戻す」用の履歴。人間が手を打つ直前（と盤面編集の直前）の状態を積む。
 * snapshot = { board: BitBoard, moves: number[], startBoard: BitBoard }
 */
export class HistoryManager {
    constructor() {
        this.stack = [];
    }

    clear() {
        this.stack = [];
    }

    push(snapshot) {
        this.stack.push(snapshot);
    }

    /** 直前の状態を取り出す。履歴が空なら null。 */
    pop() {
        return this.stack.pop() ?? null;
    }

    get length() {
        return this.stack.length;
    }
}
