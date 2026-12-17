//! 序盤の対称平均 (`symmetry.rs`) がどれだけ時間を増やすかのベンチマーク (ネイティブ)。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example opening_bench            # 深さ 6, 8
//! cargo run --release --example opening_bench -- 8       # 深さを指定
//! ```
//!
//! 初期局面から決まった乱数で 8 局打ち進め、各手数の局面で全合法手の評価値を求める時間を、
//! 平均なし (各手を 1 回読む) と平均あり (`Algo::Ids`) で比べる。各計測の前にキャッシュを空にする。

use std::time::Instant;

use bitreversi::bitboard::{Algo, BitBoard, BoardState};

const INITIAL_BLACK: u64 = 0x0000_0008_1000_0000;
const INITIAL_WHITE: u64 = 0x0000_0010_0800_0000;
const GAMES: usize = 8;
const MAX_PLY: usize = 14;

fn clear_tables() {
    bitreversi::table::cache_clear();
    bitreversi::midgame::clear_table();
    bitreversi::endgame::clear_table();
}

fn positions() -> Vec<Vec<BitBoard>> {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    (0..GAMES)
        .map(|_| {
            let mut board = BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1);
            let mut list = vec![BitBoard::new_with_validation(board.black, board.white, board.turn)];
            while list.len() <= MAX_PLY {
                board = match board.get_board_state() {
                    BoardState::Next => {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        let mut moves = board.get_legal_move();
                        for _ in 0..(seed % moves.count_ones() as u64) {
                            moves &= moves - 1;
                        }
                        board.put_stone(moves & moves.wrapping_neg())
                    }
                    BoardState::Pass(next) => next,
                    BoardState::End => break,
                };
                list.push(BitBoard::new_with_validation(board.black, board.white, board.turn));
            }
            list
        })
        .collect()
}

fn main() {
    let depths: Vec<u32> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let depths = if depths.is_empty() { vec![6, 8] } else { depths };
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();
    let games = positions();

    for depth in depths {
        println!("### 深さ {depth} ({GAMES} 局の平均)");
        println!();
        println!("| 手数 | 平均なし (ms) | 平均あり (ms) | 倍率 |");
        println!("| ---: | ---: | ---: | ---: |");
        for ply in 0..=MAX_PLY {
            let (mut plain_ms, mut sym_ms) = (0.0, 0.0);
            for game in &games {
                let Some(board) = game.get(ply) else { continue };
                if board.get_legal_move() == 0 {
                    continue;
                }
                clear_tables();
                let start = Instant::now();
                for child in board.expand() {
                    std::hint::black_box(child.iterative_deepening_search(-0xff, 0xff, depth));
                }
                plain_ms += start.elapsed().as_secs_f64() * 1000.0;

                clear_tables();
                let start = Instant::now();
                std::hint::black_box(board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth, false));
                sym_ms += start.elapsed().as_secs_f64() * 1000.0;
            }
            let n = GAMES as f64;
            println!(
                "| {ply} | {:.1} | {:.1} | {:.1} |",
                plain_ms / n,
                sym_ms / n,
                sym_ms / plain_ms.max(1e-9)
            );
        }
        println!();
    }
}
