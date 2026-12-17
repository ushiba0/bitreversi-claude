//! Multi-ProbCut の係数を決めるためのデータを作る (ネイティブ)。
//!
//! 乱数を混ぜた自己対局で局面を集め、各局面を深さ 0〜MAX 手で読んだ値を CSV で出す
//! (1 行 = 空きマス数, 深さ 0 の値, 深さ 1 の値, ..., 深さ 10 の値)。値は手番側から見た評価値。
//! 読むたびに置換表を空にするので、深い読みの結果が浅い読みの値に混ざらない。
//! 係数は `bench/mpc_fit.py` でこの CSV から求める。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example mpc_data -- 50 1 > /tmp/mpc1.csv   # 50 局, 乱数の種 1
//! ```

use bitreversi::bitboard::{Algo, BitBoard, BoardState};

const INITIAL_BLACK: u64 = 0x0000_0008_1000_0000;
const INITIAL_WHITE: u64 = 0x0000_0010_0800_0000;
const MAX_DEPTH: u32 = 10;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn nth_bit(mut moves: u64, n: u64) -> u64 {
    for _ in 0..n {
        moves &= moves - 1;
    }
    moves & moves.wrapping_neg()
}

fn clear() {
    bitreversi::table::cache_clear();
    bitreversi::midgame::clear_table();
    bitreversi::endgame::clear_table();
}

fn main() {
    let games: u32 = std::env::args().nth(1).map(|s| s.parse().unwrap()).unwrap_or(10);
    let seed: u64 = std::env::args().nth(2).map(|s| s.parse().unwrap()).unwrap_or(1);
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();
    bitreversi::midgame::set_probcut(false);
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d));

    for _ in 0..games {
        let mut board = BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1);
        let mut ply = 0;
        loop {
            let next = match board.get_board_state() {
                BoardState::End => break,
                BoardState::Pass(next) => next,
                BoardState::Next => {
                    let empties = 64 - board.count_stones();
                    if (14..=56).contains(&empties) && rng.below(2) == 0 {
                        let mut row = vec![empties.to_string()];
                        for depth in 0..=MAX_DEPTH {
                            clear();
                            row.push(bitreversi::midgame::search(&board, -0xff, 0xff, depth).to_string());
                        }
                        println!("{}", row.join(","));
                    }
                    let moves = board.get_legal_move();
                    // 序盤 8 手と、その後 1 割の手は乱数で打つ。残りは浅い読みの最善手。
                    if ply < 8 || rng.below(10) == 0 {
                        board.put_stone(nth_bit(moves, rng.below(moves.count_ones() as u64)))
                    } else {
                        clear();
                        let children = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, 2, true);
                        board.put_stone(children[0].last_move)
                    }
                }
            };
            board = next;
            ply += 1;
        }
    }
}
