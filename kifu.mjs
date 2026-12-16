// 棋譜 (f5d6 形式) の変換。
//
// マス番号 (cell id) は bit 位置で、画面左上が 63、右下が 0。
//   63 62 61 60 59 58 57 56      a1 b1 c1 d1 e1 f1 g1 h1
//   ...                     <=>  ...
//    7  6  5  4  3  2  1  0      a8 b8 c8 d8 e8 f8 g8 h8
// 初期配置は標準 (d5, e4 が黒) と同じなので、他のソフトの棋譜 (f5d6c3...) をそのまま使える。
import { BitBoard } from "./bitboard.mjs";

const COLS = "abcdefgh";

export const cellIdToCoord = (id) => COLS[7 - (id % 8)] + (8 - Math.floor(id / 8));

export const coordToCellId = (coord) => {
    const col = COLS.indexOf(coord[0]);
    const row = parseInt(coord[1], 10);
    if (col < 0 || !(row >= 1 && row <= 8)) {
        throw new Error(`Invalid coordinate: ${coord}`);
    }
    return (8 - row) * 8 + (7 - col);
};

export const movesToKifu = (moves) => moves.map(cellIdToCoord).join("");

export class KifuError extends Error {
    constructor(message, index) {
        super(message);
        this.name = "KifuError";
        this.index = index;
    }
}

const withTurn = (board, turn) => {
    const b = board.clone();
    b.turn = turn;
    return b;
};

/**
 * 棋譜文字列を解析し、各手を指した後の盤面を返す。
 * 打てる場所がない手番は自動でパスする。
 * @returns {{moves: number[], boards: BitBoard[]}} boards[i] は i 手目を打つ前の盤面。
 */
export const parseKifu = (text, startBoard = new BitBoard()) => {
    const normalized = text.toLowerCase().replace(/\s+/g, "");
    if (!/^([a-h][1-8])*$/.test(normalized)) {
        throw new KifuError("棋譜は f5d6c3 のように「列 a-h + 行 1-8」を続けて書いてください", -1);
    }

    const tokens = normalized.match(/[a-h][1-8]/g) ?? [];
    let board = startBoard.clone();
    const moves = [];
    const boards = [];

    tokens.forEach((token, index) => {
        if (board.getLegalMove() === 0n) {
            const passed = withTurn(board, -board.turn);
            if (passed.getLegalMove() === 0n) {
                throw new KifuError(`${index + 1} 手目 (${token}) の前に対局が終わっています`, index);
            }
            board = passed;
        }
        const id = coordToCellId(token);
        const bit = 1n << BigInt(id);
        if ((board.getLegalMove() & bit) === 0n) {
            throw new KifuError(`${index + 1} 手目の ${token} には打てません`, index);
        }
        boards.push(board);
        const next = board.putStone(bit);
        next.last_move = id;
        board = next;
        moves.push(id);
    });

    return { moves, boards, finalBoard: board };
};
