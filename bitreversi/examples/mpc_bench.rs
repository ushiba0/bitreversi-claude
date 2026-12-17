//! Multi-ProbCut の効果を測る (ネイティブ)。
//!
//! 乱数を混ぜた自己対局から局面を集め、各局面で全合法手を depth 手読み (`Algo::Ids`、アプリの中盤と同じ) する時間を
//! ProbCut なし・ありで比べる。ありで選んだ手を、なしで読んだ値で採点し、最善手との差 (損) も出す。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example mpc_bench -- 8 200       # 深さ 8, 200 局面
//! cargo run --release --example mpc_bench -- 8 200 10    # ProbCut ありだけ深さ 10 (時間だけ比べる)
//! ```

use std::time::Instant;

use bitreversi::bitboard::{Algo, BitBoard, BoardState};

const INITIAL_BLACK: u64 = 0x0000_0008_1000_0000;
const INITIAL_WHITE: u64 = 0x0000_0010_0800_0000;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn clear() {
    bitreversi::table::cache_clear();
    bitreversi::midgame::clear_table();
    bitreversi::endgame::clear_table();
}

/// 乱数で打ち進めた局面を集める (空き 20〜56、打てる手のある局面)。
fn positions(n: usize, seed: u64) -> Vec<BitBoard> {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut out = Vec::new();
    while out.len() < n {
        let target = 20 + (rng.next() % 37) as u32;
        let mut board = BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1);
        let mut ok = true;
        while 64 - board.count_stones() > target {
            board = match board.get_board_state() {
                BoardState::End => {
                    ok = false;
                    break;
                }
                BoardState::Pass(next) => next,
                BoardState::Next => {
                    // 半分は評価関数で一番良い手、半分は乱数の手 (ありえない局面ばかりにならないように)
                    if rng.next().is_multiple_of(2) {
                        let c = board.expand_children_orderby(Algo::Eval, 0, 0, 0, false);
                        board.put_stone(c[0].last_move)
                    } else {
                        let mut moves = board.get_legal_move();
                        for _ in 0..(rng.next() % moves.count_ones() as u64) {
                            moves &= moves - 1;
                        }
                        board.put_stone(moves & moves.wrapping_neg())
                    }
                }
            };
        }
        if ok && board.get_legal_move() != 0 {
            out.push(board);
        }
    }
    out
}

fn main() {
    let depth: u32 = std::env::args().nth(1).map(|s| s.parse().unwrap()).unwrap_or(8);
    let n: usize = std::env::args().nth(2).map(|s| s.parse().unwrap()).unwrap_or(100);
    let depth_on: u32 = std::env::args().nth(3).map(|s| s.parse().unwrap()).unwrap_or(depth);
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();

    let (mut ms_off, mut ms_on, mut same, mut loss_sum, mut loss_max, mut big) = (0.0, 0.0, 0, 0, 0, 0);
    let boards = positions(n, 7);
    for board in &boards {
        clear();
        bitreversi::midgame::set_probcut(false);
        let start = Instant::now();
        let off = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth, false);
        ms_off += start.elapsed().as_secs_f64() * 1000.0;

        clear();
        bitreversi::midgame::set_probcut(true);
        let start = Instant::now();
        let on = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth_on, false);
        ms_on += start.elapsed().as_secs_f64() * 1000.0;

        let chosen = on[0].last_move;
        let value = off.iter().find(|c| c.last_move == chosen).unwrap().eval;
        let loss = off[0].eval - value;
        if loss == 0 {
            same += 1;
        }
        if loss >= 4 {
            big += 1;
        }
        loss_sum += loss;
        loss_max = loss_max.max(loss);
    }
    println!(
        "深さ {depth} (ありは {depth_on}), {n} 局面: なし {ms_off:.0} ms, あり {ms_on:.0} ms ({:.2} 倍速), 最善手と同じ値の手 {same}/{n}, 損の平均 {:.2}, 損 4 以上 {big}, 最大の損 {loss_max}",
        ms_off / ms_on,
        loss_sum as f64 / n as f64
    );
}
