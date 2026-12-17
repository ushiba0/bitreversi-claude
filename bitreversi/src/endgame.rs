//! 終盤の完全読み (石数差を最後まで読み切る)。
//!
//! 盤面は「手番側の石 (player)」と「相手の石 (opponent)」の u64 2 つで持ち、評価値は手番側から見た石数差
//! (`BitBoard::diff()` と同じく、空きマスは勝者に加えない)。
//! - 空きが多いところ: NegaScout + 置換表 + 速さ優先 (相手の打てる手が少ない順、空きが多いうちは評価関数も加味) の Move Ordering
//! - 空きが `SHALLOW_EMPTIES` 以下: 置換表も並べ替えも使わず、空きマスを直接試す軽い探索
//! - 空き 1: 最後の 1 手は返る石の数から直接計算する

use std::sync::Mutex;
use std::sync::atomic::Ordering;

use once_cell::sync::Lazy;

use crate::bitboard::{BitBoard, calc_flip, calc_legal_move_for};
use crate::minimax::STAT_READ_NODES;

/// この空きマス数以下は置換表を使わない軽い探索にする。
pub(crate) const SHALLOW_EMPTIES: u32 = 6;
/// 置換表のエントリ数 (2 の累乗)。1 エントリ 24 バイトなので約 12 MB。
const TABLE_BITS: u32 = 19;
/// この空きマス数以上では、Move Ordering に評価関数も加える。
const EVAL_ORDER_EMPTIES: u32 = 12;
/// この空きマス数以上では、評価関数の代わりに浅い読み (`SEARCH_ORDER_DEPTH` 手) の値で並べる。
const SEARCH_ORDER_EMPTIES: u32 = 18;
/// 並べ替えに使う浅い読みの深さ。
const SEARCH_ORDER_DEPTH: u32 = 2;
/// 評価関数と合わせるときの、相手の打てる手 1 つあたりの重み。
const MOBILITY_WEIGHT: i32 = 2;
const INF: i32 = 127;
const CORNERS: u64 = 0x8100_0000_0000_0081;
/// 根の手を並べるときの中盤探索の深さ。
const ROOT_ORDER_DEPTH: u32 = 4;

#[derive(Clone, Copy, Default)]
struct Entry {
    player: u64,
    opponent: u64,
    lower: i8,
    upper: i8,
    best_move: u8,
}

/// 置換表。キーは盤面そのもの (player, opponent) で、衝突したら新しい方で上書きする。
/// 局面数に関係なく大きさが一定なので、長く遊んでもメモリが増え続けない。
static TABLE: Lazy<Mutex<Vec<Entry>>> = Lazy::new(|| Mutex::new(vec![Entry::default(); 1 << TABLE_BITS]));

#[inline(always)]
fn table_index(player: u64, opponent: u64) -> usize {
    let h = player.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ opponent.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    (h >> (64 - TABLE_BITS)) as usize
}

/// 置換表を空にする。
pub fn clear_table() {
    TABLE.lock().unwrap().fill(Entry::default());
}

/// 手番側から見た、最後まで打ったときの石数差を返す。
pub fn solve(board: &BitBoard) -> i32 {
    let (player, opponent) = if board.turn == 1 {
        (board.black, board.white)
    } else {
        (board.white, board.black)
    };
    let mut table = TABLE.lock().unwrap();
    let mut solver = Solver {
        table: &mut table,
        nodes: 0,
    };
    let score = solver.search(player, opponent, -INF, INF);
    STAT_READ_NODES.fetch_add(solver.nodes, Ordering::Relaxed);
    score
}

/// 打つ手を決めるための読み切り。最善手の値だけを正確に求め、ほかの手は「最善手より良くない」ことだけを
/// 確かめる (全部の手を正確に読むより速い)。
///
/// 戻り値は `board.expand()` と同じ順の (着手の bit, 手番側から見た値)。最善手 (値が最大の手) の値は正確な
/// 石数差で、ほかの手の値は「最善手より良くない」ことを表す、最善手より小さい値 (正確な値ではない)。
/// `alpha`, `beta` に (-1, 1) を渡すと勝ち・負け・引き分けだけを読む (値は -1, 0, 1 のどれかに丸めた範囲になる)。
pub fn solve_best(board: &BitBoard, alpha: i32, beta: i32) -> Vec<(u64, i32)> {
    let children = board.expand();
    // 根の手は浅い中盤探索で並べる。最初に読む手が最善手だと、ほかの手は狭い窓ですぐ打ち切れる。
    let mut order: Vec<(i32, usize)> = children
        .iter()
        .enumerate()
        .map(|(i, child)| (crate::midgame::search(child, -0xff, 0xff, ROOT_ORDER_DEPTH), i))
        .collect();
    order.sort_unstable();

    let mut table = TABLE.lock().unwrap();
    let mut solver = Solver {
        table: &mut table,
        nodes: 0,
    };
    let mut values = vec![(0u64, 0i32); children.len()];
    let mut alpha = alpha;
    let mut best = -INF;
    let mut best_index = 0;
    for (rank, &(_, i)) in order.iter().enumerate() {
        let child = &children[i];
        let (player, opponent) = if child.turn == 1 {
            (child.black, child.white)
        } else {
            (child.white, child.black)
        };
        let mut v = if rank == 0 {
            -solver.search(player, opponent, -beta, -alpha)
        } else {
            -solver.search(player, opponent, -alpha - 1, -alpha)
        };
        if rank > 0 && alpha < v && v < beta {
            v = -solver.search(player, opponent, -beta, -v);
        }
        values[i] = (child.last_move, v);
        if v > best {
            best = v;
            best_index = i;
            alpha = alpha.max(v);
            if alpha >= beta {
                // 窓の上端に届いたら残りの手は読まない (値は上端として返す)
                for &(_, j) in &order[rank + 1..] {
                    values[j] = (children[j].last_move, -INF);
                }
                break;
            }
        }
    }
    STAT_READ_NODES.fetch_add(solver.nodes, Ordering::Relaxed);
    // 狭い窓で「最善手より良くない」と分かった手は、最善手と同じ値の可能性もあるが、
    // 並べたときに最善手が必ず先頭に来るよう最善手より小さい値にする。
    for (i, value) in values.iter_mut().enumerate() {
        if i != best_index {
            value.1 = value.1.min(best - 1);
        }
    }
    values
}

/// 空きが `SHALLOW_EMPTIES` 以下の局面を、窓 (alpha, beta) で読み切る (fail-soft)。中盤探索の末端で使う。
/// 置換表は使わない。探索したノード数を nodes に足す。
pub(crate) fn solve_shallow(player: u64, opponent: u64, alpha: i32, beta: i32, nodes: &mut u64) -> i32 {
    debug_assert!((!(player | opponent)).count_ones() <= SHALLOW_EMPTIES);
    let mut solver = Solver { table: &mut [], nodes: 0 };
    let score = solver.search_shallow(player, opponent, alpha, beta);
    *nodes += solver.nodes;
    score
}

/// 並べ替え用の浅い読み (置換表なし、alpha-beta)。並べ替えの評価関数と同じく、手番側を黒とみなして評価する。
fn shallow_eval(player: u64, opponent: u64, depth: u32, mut alpha: i32, beta: i32) -> i32 {
    if depth == 0 {
        return crate::eval::evaluate(player, opponent) as i32;
    }
    let mut moves = calc_legal_move_for(player, opponent);
    if moves == 0 {
        if calc_legal_move_for(opponent, player) == 0 {
            return final_score(player, opponent);
        }
        return -shallow_eval(opponent, player, depth, -beta, -alpha);
    }
    let mut best = -10_000;
    while moves != 0 {
        let hand = moves & moves.wrapping_neg();
        moves ^= hand;
        let flip = calc_flip(player, opponent, hand);
        let v = -shallow_eval(opponent ^ flip, player ^ flip ^ hand, depth - 1, -beta, -alpha);
        if v > best {
            best = v;
            if v > alpha {
                alpha = v;
                if alpha >= beta {
                    break;
                }
            }
        }
    }
    best
}

struct Solver<'a> {
    table: &'a mut [Entry],
    nodes: u64,
}

/// 双方とも打てなくなった時点の石数差。
#[inline(always)]
fn final_score(player: u64, opponent: u64) -> i32 {
    player.count_ones() as i32 - opponent.count_ones() as i32
}

impl Solver<'_> {
    fn search(&mut self, player: u64, opponent: u64, mut alpha: i32, mut beta: i32) -> i32 {
        let empties = (!(player | opponent)).count_ones();
        if empties <= SHALLOW_EMPTIES {
            return self.search_shallow(player, opponent, alpha, beta);
        }
        self.nodes += 1;

        let mut moves = calc_legal_move_for(player, opponent);
        if moves == 0 {
            if calc_legal_move_for(opponent, player) == 0 {
                return final_score(player, opponent);
            }
            return -self.search(opponent, player, -beta, -alpha); // パス
        }

        // 置換表で窓を狭める。前回の最善手は最初に読む。
        let index = table_index(player, opponent);
        let mut best_move = 64u8;
        let entry = self.table[index];
        if entry.player == player && entry.opponent == opponent {
            let (lower, upper) = (entry.lower as i32, entry.upper as i32);
            if lower >= beta || lower == upper {
                return lower;
            }
            if upper <= alpha {
                return upper;
            }
            alpha = alpha.max(lower);
            beta = beta.min(upper);
            best_move = entry.best_move;
        }

        // 子局面を作り、相手の打てる手が少ない順 (隅は 2 手分と数える) に並べる。
        // 空きが多いうちは評価関数 (相手から見た値) も足す。前回の最善手は常に先頭。
        let mut children = [(0i32, 0u64, 0u64, 0u8); 32];
        let mut n = 0;
        while moves != 0 {
            let square = moves.trailing_zeros() as u8;
            let hand = 1u64 << square;
            moves ^= hand;
            let flip = calc_flip(player, opponent, hand);
            let (next_player, next_opponent) = (opponent ^ flip, player ^ flip ^ hand);
            let key = if square == best_move {
                -1000
            } else {
                let reply = calc_legal_move_for(next_player, next_opponent);
                let mobility = (reply.count_ones() + (reply & CORNERS).count_ones()) as i32;
                if empties >= SEARCH_ORDER_EMPTIES {
                    mobility * MOBILITY_WEIGHT + shallow_eval(next_player, next_opponent, SEARCH_ORDER_DEPTH, -10_000, 10_000)
                } else if empties >= EVAL_ORDER_EMPTIES {
                    mobility * MOBILITY_WEIGHT + crate::eval::evaluate(next_player, next_opponent) as i32
                } else {
                    mobility
                }
            };
            children[n] = (key, next_player, next_opponent, square);
            n += 1;
        }
        let children = &mut children[..n];
        children.sort_unstable_by_key(|c| c.0);

        // NegaScout: 最初の手だけ普通の窓で読み、残りは「それより良いか」だけを狭い窓で確かめる。
        let (alpha0, beta0) = (alpha, beta);
        let mut best = -INF;
        for (i, &(_, next_player, next_opponent, square)) in children.iter().enumerate() {
            let mut v = if i == 0 {
                -self.search(next_player, next_opponent, -beta, -alpha)
            } else {
                -self.search(next_player, next_opponent, -alpha - 1, -alpha)
            };
            if i > 0 && alpha < v && v < beta {
                v = -self.search(next_player, next_opponent, -beta, -v);
            }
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

        let lower = if best > alpha0 { best } else { -64 };
        let upper = if best < beta0 { best } else { 64 };
        self.table[index] = Entry {
            player,
            opponent,
            lower: lower as i8,
            upper: upper as i8,
            best_move,
        };
        best
    }

    /// 空きが少ない局面の探索。置換表も並べ替えも使わず、空きマスに順に打ってみる。
    fn search_shallow(&mut self, player: u64, opponent: u64, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        let empty = !(player | opponent);
        if empty.count_ones() == 1 {
            return Self::last_move(player, opponent, empty);
        }

        let mut best = -INF;
        let mut rest = empty;
        while rest != 0 {
            let hand = rest & rest.wrapping_neg();
            rest ^= hand;
            let flip = calc_flip(player, opponent, hand);
            if flip == 0 {
                continue;
            }
            let v = -self.search_shallow(opponent ^ flip, player ^ flip ^ hand, -beta, -alpha);
            if v > best {
                best = v;
                if v > alpha {
                    alpha = v;
                    if alpha >= beta {
                        return best;
                    }
                }
            }
        }

        if best == -INF {
            // 打てる手がない
            if calc_legal_move_for(opponent, player) == 0 {
                return final_score(player, opponent);
            }
            return -self.search_shallow(opponent, player, -beta, -alpha); // パス
        }
        best
    }

    /// 空き 1 マス (hand) の局面の最終石数差。打てる側が打ち、どちらも打てなければそのまま終局。
    #[inline(always)]
    fn last_move(player: u64, opponent: u64, hand: u64) -> i32 {
        let flip = calc_flip(player, opponent, hand);
        if flip != 0 {
            return final_score(player ^ flip ^ hand, opponent ^ flip);
        }
        let flip = calc_flip(opponent, player, hand);
        if flip != 0 {
            return final_score(player ^ flip, opponent ^ flip ^ hand);
        }
        final_score(player, opponent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitboard::{Algo, BoardState};

    const INITIAL_BLACK: u64 = 0x0000_0008_1000_0000;
    const INITIAL_WHITE: u64 = 0x0000_0010_0800_0000;

    /// 初期局面から乱数で打ち進め、空きが `empties` になった局面を返す (途中で終局したら None)。
    fn random_position(seed: &mut u64, empties: u32) -> Option<BitBoard> {
        let mut board = BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1);
        while 64 - board.count_stones() > empties {
            board = match board.get_board_state() {
                BoardState::End => return None,
                BoardState::Pass(next) => next,
                BoardState::Next => {
                    *seed ^= *seed << 13;
                    *seed ^= *seed >> 7;
                    *seed ^= *seed << 17;
                    let mut moves = board.get_legal_move();
                    for _ in 0..(*seed % moves.count_ones() as u64) {
                        moves &= moves - 1;
                    }
                    board.put_stone(moves & moves.wrapping_neg())
                }
            };
        }
        Some(board)
    }

    /// 新しい探索の結果が、置換表も枝刈りの工夫もない素朴な読み切り (`nega_alpha`) と一致する。
    /// 黒番・白番・パス・途中終局を含む乱数局面で確かめる。
    #[test]
    fn solve_matches_plain_search() {
        crate::eval::ensure_weight_initialized().unwrap();
        let mut seed = 0x2545_f491_4f6c_dd1d;
        let mut checked = 0;
        for empties in 0..=13 {
            for _ in 0..30 {
                let Some(board) = random_position(&mut seed, empties) else {
                    continue;
                };
                assert_eq!(solve(&board), board.nega_alpha(-64, 64), "{}", board.convert_to_string());
                checked += 1;
            }
        }
        assert!(checked > 300);
    }

    /// 最善手だけを読む `solve_best` の最善手の値が、全部の手を正確に読んだときの最大値と一致し、
    /// 選んだ手が本当にその値の手で、ほかの手は最善手より小さい値になっている。
    #[test]
    fn solve_best_finds_best_move() {
        crate::eval::ensure_weight_initialized().unwrap();
        let mut seed = 0x1234_5678_9abc_def1;
        let mut checked = 0;
        for empties in 1..=14 {
            for _ in 0..20 {
                let Some(board) = random_position(&mut seed, empties) else {
                    continue;
                };
                if board.get_legal_move() == 0 {
                    continue;
                }
                let exact: Vec<i32> = board.expand().iter().map(|child| -child.nega_alpha(-64, 64)).collect();
                let best = *exact.iter().max().unwrap();
                let got = solve_best(&board, -64, 64);
                let (i, &(_, v)) = got.iter().enumerate().max_by_key(|(_, x)| x.1).unwrap();
                assert_eq!(v, best, "{}", board.convert_to_string());
                assert_eq!(exact[i], best, "{}", board.convert_to_string());
                assert_eq!(got.iter().filter(|x| x.1 == best).count(), 1);
                // 勝ち負けだけを読んだ場合は、最善手の勝ち負けが一致する
                let wld = solve_best(&board, -1, 1);
                let w = wld.iter().map(|x| x.1).max().unwrap();
                assert_eq!(w.signum(), best.signum(), "{}", board.convert_to_string());
                checked += 1;
            }
        }
        assert!(checked > 200);
    }

    fn cell(bit: u64) -> String {
        let i = 63 - bit.trailing_zeros();
        format!("{}{}", (b'a' + (i % 8) as u8) as char, i / 8 + 1)
    }

    /// `bench/endgame_positions.txt` の空き 14・16 の局面で、全合法手の評価値が高速化前の実装の結果と同じ。
    #[test]
    fn matches_results_before_speedup() {
        crate::eval::ensure_weight_initialized().unwrap();
        // 高速化前 (置換表付き AlphaBeta) で求めた値。並びは評価値の高い順、同点はマスの番号順。
        let expected = [
            ("825efc981830100,101010367e7c7cfc,1", "c1:-12 g7:-22 e2:-22 g8:-36 a7:-40"),
            (
                "e04246da8180,43d1f3d39257e4f,1",
                "h1:20 e1:20 c1:16 c8:14 d8:8 d1:8 b1:8 g2:4 g1:-12",
            ),
            (
                "7c0d170d1111207c,807068726e6e1e00,1",
                "a6:-6 a2:-6 a4:-10 a5:-12 a7:-14 b7:-16 a3:-18 h7:-30 g8:-36",
            ),
            (
                "a49dafc1e3130104,4060503e1c6c3c28,1",
                "b7:0 d1:0 a6:-4 g8:-6 g7:-6 a7:-8 d8:-14 b8:-18",
            ),
            ("25dfc981830100,1020367e7c7cfc,1", "e1:-24 a7:-34 e2:-34 c1:-34 d1:-38 g8:-42"),
            (
                "e04246da8482,43d1f3d39257a49,1",
                "h7:20 b1:8 f8:4 e1:4 c1:4 c8:-2 d8:-6 g2:-6 g1:-10 d1:-10",
            ),
            (
                "7801130d1b172c7c,807c6c7264681000,1",
                "f1:-12 a6:-18 g2:-24 a2:-24 a5:-25 a4:-32 a3:-34 b7:-36",
            ),
            (
                "a4bd9f0123130104,4060fe5c6c3c28,1",
                "b7:6 a7:3 a5:0 d8:-4 g7:-6 g8:-10 b8:-12 a6:-14",
            ),
        ];
        for (board_str, want) in expected {
            let board = BitBoard::convert_from_str(board_str);
            let mut children = board.expand_children_orderby(Algo::MTDf, -0xff, 0xff, 0xff, false);
            children.sort_by_key(|c| (-c.eval, c.last_move));
            let got: Vec<String> = children.iter().map(|c| format!("{}:{}", cell(c.last_move), c.eval)).collect();
            assert_eq!(got.join(" "), want, "{board_str}");
        }
    }
}
