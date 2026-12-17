//! 中盤の探索 (評価関数を使った depth 手読み)。
//!
//! 求める値は従来の `nega_alpha_eval_with_map` と同じ「depth 手先を評価関数で評価した MiniMax 値」:
//! - 空きが `SHALLOW_EMPTIES` (6) 以下になったら最後まで読み切った石数差
//! - 残り深さ 0 なら評価関数 (パスや終局の局面でも評価関数)
//! - パスは深さを減らさない。終局は石数差
//!
//! 盤面は「手番側の石 (player)」と「相手の石 (opponent)」の u64 2 つと、手番が黒かどうかで持つ
//! (評価関数は黒白で対称とは限らないので色も必要)。
//! - 反復深化 (0, 3, 6, 7, 8, ... 手) + 前回の値のまわりの狭い窓 (aspiration) + NegaScout
//! - 大きさ一定の置換表 (前回の最善手を最初に読む)。残り 1 手の局面は置換表を使わない
//! - 子局面の並べ替えは「相手の打てる手が少ない順 (隅は 2 手分)」。評価関数で並べるより、並べ替えの
//!   計算が軽いぶん全体で速い
//! - 残り 1 手の局面は子を評価関数で評価して最大値を取るだけ。β 以上が見つかった時点で打ち切る
//! - 子局面は Vec を使わず配列に作る
//! - 設定で Multi-ProbCut を使える (`set_probcut`)。浅い読みから深い読みの値を予想して枝を早めに切る (`probcut.rs`)

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use once_cell::sync::Lazy;

use crate::bitboard::{BitBoard, calc_flip, calc_legal_move_for};
use crate::endgame::{SHALLOW_EMPTIES, solve_shallow};
use crate::minimax::{STAT_CACHE_HIT, STAT_READ_NODES};

/// 置換表のエントリ数 (2 の累乗)。1 エントリ 24 バイトなので約 12 MB。
const TABLE_BITS: u32 = 19;
/// 置換表の「上限なし・下限なし」。
const NO_BOUND: i16 = i16::MAX;

const FLAG_USED: u8 = 1;
const FLAG_BLACK: u8 = 2;
const FLAG_COMPLETE: u8 = 4;
const CORNERS: u64 = 0x8100_0000_0000_0081;

#[derive(Clone, Copy, Default)]
struct Entry {
    player: u64,
    opponent: u64,
    lower: i16,
    upper: i16,
    depth: u8,
    flags: u8,
    best_move: u8,
}

/// 置換表。キーは盤面そのもの (player, opponent, 手番の色) で、衝突したら新しい方で上書きする。
/// 局面数に関係なく大きさが一定なので、長く遊んでもメモリが増え続けない。
static TABLE: Lazy<Mutex<Vec<Entry>>> = Lazy::new(|| Mutex::new(vec![Entry::default(); 1 << TABLE_BITS]));

#[inline(always)]
fn table_index(player: u64, opponent: u64, black: bool) -> usize {
    let h = player.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ opponent.wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ black as u64;
    (h >> (64 - TABLE_BITS)) as usize
}

/// Multi-ProbCut を使うか (アプリの設定で切り替える)。
static PROBCUT: AtomicBool = AtomicBool::new(false);

/// Multi-ProbCut を使うかを設定する。切り替えたときは置換表を空にする
/// (ProbCut で求めた値は近似なので、切った後に使い回さない)。
pub fn set_probcut(enabled: bool) {
    if PROBCUT.swap(enabled, Ordering::Relaxed) != enabled {
        clear_table();
    }
}

/// Multi-ProbCut を使う設定か。
pub fn probcut_enabled() -> bool {
    PROBCUT.load(Ordering::Relaxed)
}

/// 置換表を空にする。
pub fn clear_table() {
    TABLE.lock().unwrap().fill(Entry::default());
}

/// 置換表に入っている局面の数。
pub fn table_len() -> usize {
    TABLE.lock().unwrap().iter().filter(|e| e.flags & FLAG_USED != 0).count()
}

/// 手番側から見た評価関数の値 (`BitBoard::get_eval()` と同じ)。
#[inline(always)]
fn evaluate(player: u64, opponent: u64, black: bool) -> i32 {
    if black {
        crate::eval::evaluate(player, opponent) as i32
    } else {
        -(crate::eval::evaluate(opponent, player) as i32)
    }
}

/// 反復深化で depth 手読みした、手番側から見た評価値を返す。
/// 途中で最後まで読み切れた場合は、その時点の値 (石数差) を返す。
pub fn search(board: &BitBoard, alpha: i32, beta: i32, depth: u32) -> i32 {
    let (player, opponent) = if board.turn == 1 {
        (board.black, board.white)
    } else {
        (board.white, board.black)
    };
    let black = board.turn == 1;
    let mut table = TABLE.lock().unwrap();
    let mut searcher = Searcher {
        table: &mut table,
        nodes: 0,
        hits: 0,
        probcut: probcut_enabled(),
    };

    let max_depth = 64 - board.count_stones();
    let depth = depth.min(max_depth);
    let mut current_depth = 0;
    let mut score = 0;
    let result = loop {
        // 2 回目以降は前回の値のまわりの狭い窓で読み、外れたら全体の窓で読み直す。
        let (a, b) = if current_depth >= 3 {
            (score - 5, score + 5)
        } else {
            (alpha, beta)
        };
        let (mut v, mut complete) = searcher.search(player, opponent, black, a, b, current_depth);
        if v <= a || v >= b {
            (v, complete) = searcher.search(player, opponent, black, alpha, beta, current_depth);
        }
        score = v;

        if complete || current_depth >= depth {
            break score;
        }
        current_depth += if current_depth <= 10 && current_depth + 3 < depth { 3 } else { 1 };
    };
    STAT_READ_NODES.fetch_add(searcher.nodes, Ordering::Relaxed);
    STAT_CACHE_HIT.fetch_add(searcher.hits, Ordering::Relaxed);
    result
}

struct Searcher<'a> {
    table: &'a mut [Entry],
    /// 探索したノード数
    nodes: u64,
    /// 置換表の値を使えた回数
    hits: u64,
    /// Multi-ProbCut を使うか
    probcut: bool,
}

impl Searcher<'_> {
    /// (評価値, 最後まで読み切れたか) を返す。評価値は窓の外なら上限・下限 (fail-soft)。
    fn search(&mut self, player: u64, opponent: u64, black: bool, mut alpha: i32, mut beta: i32, depth: u32) -> (i32, bool) {
        let empties = (!(player | opponent)).count_ones();
        if empties <= SHALLOW_EMPTIES {
            return (solve_shallow(player, opponent, alpha, beta, &mut self.nodes), true);
        }
        self.nodes += 1;

        if depth == 0 {
            return (evaluate(player, opponent, black), false);
        }

        if depth == 1 && empties > SHALLOW_EMPTIES + 1 {
            let moves = calc_legal_move_for(player, opponent);
            if moves != 0 {
                return (self.search_last_ply(player, opponent, black, moves, beta), false);
            }
        }

        // 置換表: 同じかより深く読んだ結果 (または読み切った結果) があれば窓を狭める。前回の最善手は最初に読む。
        let index = table_index(player, opponent, black);
        let mut best_move = 64u8;
        let entry = self.table[index];
        if entry.flags & FLAG_USED != 0
            && entry.player == player
            && entry.opponent == opponent
            && (entry.flags & FLAG_BLACK != 0) == black
        {
            best_move = entry.best_move;
            let complete = entry.flags & FLAG_COMPLETE != 0;
            if complete || entry.depth as u32 >= depth {
                self.hits += 1;
                let (lower, upper) = (entry.lower as i32, entry.upper as i32);
                if upper <= alpha {
                    return (upper, complete);
                }
                if lower >= beta || lower == upper {
                    return (lower, complete);
                }
                alpha = alpha.max(lower);
                beta = beta.min(upper);
            }
        }

        if self.probcut
            && let Some(v) = self.try_probcut(player, opponent, black, alpha, beta, depth, empties)
        {
            return (v, false);
        }

        let moves = calc_legal_move_for(player, opponent);
        if moves == 0 {
            if calc_legal_move_for(opponent, player) == 0 {
                // 終局
                let v = player.count_ones() as i32 - opponent.count_ones() as i32;
                self.store(index, player, opponent, black, v, v, depth, best_move, true);
                return (v, true);
            }
            // パス (深さは減らさない)
            let (v, complete) = self.search(opponent, player, !black, -beta, -alpha, depth);
            let v = -v;
            self.store_result(index, player, opponent, black, v, alpha, beta, depth, best_move, complete);
            return (v, complete);
        }

        // 子局面を作り、相手の打てる手が少ない順 (隅は 2 手分と数える) に並べる。前回の最善手は常に先頭。
        let mut children = [(0i32, 0u64, 0u64, 0u8); 32];
        let mut n = 0;
        let mut rest = moves;
        while rest != 0 {
            let square = rest.trailing_zeros() as u8;
            let hand = 1u64 << square;
            rest ^= hand;
            let flip = calc_flip(player, opponent, hand);
            let (next_player, next_opponent) = (opponent ^ flip, player ^ flip ^ hand);
            let key = if square == best_move {
                i32::MIN
            } else {
                let reply = calc_legal_move_for(next_player, next_opponent);
                (reply.count_ones() + (reply & CORNERS).count_ones()) as i32
            };
            children[n] = (key, next_player, next_opponent, square);
            n += 1;
        }
        let children = &mut children[..n];
        children.sort_unstable_by_key(|c| c.0);

        // NegaScout: 最初の手だけ普通の窓で読み、残りは「それより良いか」だけを狭い窓で確かめる。
        let (alpha0, beta0) = (alpha, beta);
        let mut best = i32::MIN;
        let mut complete = true;
        for (i, &(_, next_player, next_opponent, square)) in children.iter().enumerate() {
            let (mut v, mut c) = if i == 0 {
                self.search(next_player, next_opponent, !black, -beta, -alpha, depth - 1)
            } else {
                self.search(next_player, next_opponent, !black, -alpha - 1, -alpha, depth - 1)
            };
            v = -v;
            if i > 0 && alpha < v && v < beta {
                (v, c) = self.search(next_player, next_opponent, !black, -beta, -v, depth - 1);
                v = -v;
            }
            complete &= c;
            if v > best {
                best = v;
                best_move = square;
                if v > alpha {
                    alpha = v;
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }

        self.store_result(index, player, opponent, black, best, alpha0, beta0, depth, best_move, complete);
        (best, complete)
    }

    /// Multi-ProbCut。浅く読んだ値から深く読んだ値を予想し、窓の外になるとほぼ確実なら読まずに打ち切る。
    /// 深く読んだ値 ≒ a × 浅く読んだ値 + b、予想の外れ方の標準偏差 σ (`probcut::params`) を使い、
    /// 「浅い値が (β + t σ - b) / a 以上」なら β 以上、「(α - t σ - b) / a 以下」なら α 以下とみなす。
    #[allow(clippy::too_many_arguments)]
    fn try_probcut(
        &mut self,
        player: u64,
        opponent: u64,
        black: bool,
        alpha: i32,
        beta: i32,
        depth: u32,
        empties: u32,
    ) -> Option<i32> {
        let p = crate::probcut::params(depth, empties)?;
        let margin = crate::probcut::T * p.sigma;
        if beta < crate::probcut::MAX_SCORE {
            let bound = ((beta as f32 + margin - p.b) / p.a).ceil() as i32;
            if bound < crate::probcut::MAX_SCORE {
                let (v, _) = self.search(player, opponent, black, bound - 1, bound, p.shallow);
                if v >= bound {
                    return Some(beta);
                }
            }
        }
        if alpha > -crate::probcut::MAX_SCORE {
            let bound = ((alpha as f32 - margin - p.b) / p.a).floor() as i32;
            if bound > -crate::probcut::MAX_SCORE {
                let (v, _) = self.search(player, opponent, black, bound, bound + 1, p.shallow);
                if v <= bound {
                    return Some(alpha);
                }
            }
        }
        None
    }

    /// 残り 1 手の局面 (打てる手がある場合)。子局面の評価関数の最大値を求める。
    /// β 以上が見つかったらそこで打ち切る (fail-soft)。置換表は使わない (読み直す方が速い)。
    fn search_last_ply(&mut self, player: u64, opponent: u64, black: bool, mut moves: u64, beta: i32) -> i32 {
        let mut best = i32::MIN;
        while moves != 0 {
            let hand = moves & moves.wrapping_neg();
            moves ^= hand;
            let flip = calc_flip(player, opponent, hand);
            self.nodes += 1;
            let v = -evaluate(opponent ^ flip, player ^ flip ^ hand, !black);
            if v > best {
                best = v;
                if v >= beta {
                    break;
                }
            }
        }
        best
    }

    /// 窓 (alpha, beta) で読んだ結果 v を、下限・上限・正確な値のどれかとして置換表に入れる。
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn store_result(
        &mut self,
        index: usize,
        player: u64,
        opponent: u64,
        black: bool,
        v: i32,
        alpha: i32,
        beta: i32,
        depth: u32,
        best_move: u8,
        complete: bool,
    ) {
        let lower = if v > alpha { v } else { -(NO_BOUND as i32) };
        let upper = if v < beta { v } else { NO_BOUND as i32 };
        self.store(index, player, opponent, black, lower, upper, depth, best_move, complete);
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn store(
        &mut self,
        index: usize,
        player: u64,
        opponent: u64,
        black: bool,
        lower: i32,
        upper: i32,
        depth: u32,
        best_move: u8,
        complete: bool,
    ) {
        self.table[index] = Entry {
            player,
            opponent,
            lower: lower as i16,
            upper: upper as i16,
            depth: depth.min(255) as u8,
            flags: FLAG_USED | if black { FLAG_BLACK } else { 0 } | if complete { FLAG_COMPLETE } else { 0 },
            best_move,
        };
    }
}
