//! 設定の違う 2 つの AI を対局させて強さと時間を比べる (ネイティブ)。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example engine_match -- d8:l20:best:pc1 d8:l18:all:pc0 20 1
//! ```
//!
//! 引数: AI の設定 A, B, 序盤の数, 乱数の種。設定は `:` 区切りで
//! - `dN`: 序盤・中盤の読みの深さ
//! - `lN`: 空きがこの数以下なら終盤を読み切る
//! - `all` / `best`: 読み切りで全部の手を正確に読む (変更前) か、最善手だけを正確に読むか
//! - `pc0` / `pc1`: Multi-ProbCut を使わない / 使う
//!
//! 乱数で 8 手打った局面を序盤とし、各序盤で A が黒・白の両方を持って 2 局打つ。
//! 公平にするため 1 手ごとに置換表を空にする (アプリでは対局中に置換表を使い回すので、実際はもう少し速い)。
//! `--positions 20,22,24` を付けると、対局中に空きがその数になった局面を標準エラーに書き出す。

use std::time::Instant;

use bitreversi::bitboard::{Algo, BitBoard, BoardState};

const INITIAL_BLACK: u64 = 0x0000_0008_1000_0000;
const INITIAL_WHITE: u64 = 0x0000_0010_0800_0000;
const OPENING_PLIES: u32 = 8;

#[derive(Clone, Debug)]
struct Config {
    depth: u32,
    last: u32,
    best_only: bool,
    probcut: bool,
}

impl Config {
    fn parse(s: &str) -> Config {
        let mut c = Config {
            depth: 8,
            last: 18,
            best_only: false,
            probcut: false,
        };
        for part in s.split(':') {
            match part {
                "all" => c.best_only = false,
                "best" => c.best_only = true,
                "pc0" => c.probcut = false,
                "pc1" => c.probcut = true,
                _ if part.starts_with('d') => c.depth = part[1..].parse().unwrap(),
                _ if part.starts_with('l') => c.last = part[1..].parse().unwrap(),
                _ => panic!("unknown option {part}"),
            }
        }
        c
    }
}

#[derive(Default)]
struct Stats {
    total_ms: f64,
    max_ms: f64,
    moves: u32,
}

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

fn choose(board: &BitBoard, c: &Config) -> u64 {
    clear();
    bitreversi::midgame::set_probcut(c.probcut);
    let empties = 64 - board.count_stones();
    if empties <= c.last {
        if c.best_only {
            let r = bitreversi::endgame::solve_best(board, -64, 64);
            r.iter().max_by_key(|x| x.1).unwrap().0
        } else {
            board.expand_children_orderby(Algo::MTDf, -0xff, 0xff, 0xff, false)[0].last_move
        }
    } else {
        board.expand_children_orderby(Algo::Ids, -0xff, 0xff, c.depth, false)[0].last_move
    }
}

/// 黒から見た最終石数差。
fn play(opening: &BitBoard, black: &Config, white: &Config, stats: &mut [Stats; 2], dump: &[u32]) -> i32 {
    let mut board = BitBoard::new_with_validation(opening.black, opening.white, opening.turn);
    loop {
        board = match board.get_board_state() {
            BoardState::End => return board.diff() * board.turn,
            BoardState::Pass(next) => next,
            BoardState::Next => {
                let empties = 64 - board.count_stones();
                if dump.contains(&empties) {
                    eprintln!("{}", board.convert_to_string());
                }
                let side = if board.turn == 1 { 0 } else { 1 };
                let c = if side == 0 { black } else { white };
                let start = Instant::now();
                let m = choose(&board, c);
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                stats[side].total_ms += ms;
                stats[side].max_ms = stats[side].max_ms.max(ms);
                stats[side].moves += 1;
                board.put_stone(m)
            }
        };
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let a = Config::parse(&args[1]);
    let b = Config::parse(&args[2]);
    let openings: u32 = args[3].parse().unwrap();
    let seed: u64 = args[4].parse().unwrap();
    let dump: Vec<u32> = match args.iter().position(|s| s == "--positions") {
        Some(i) => args[i + 1].split(',').map(|s| s.parse().unwrap()).collect(),
        None => vec![],
    };
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed.wrapping_mul(0x2545_f491_4f6c_dd1d));

    let (mut win, mut draw, mut lose, mut diff) = (0, 0, 0, 0);
    let mut stats_a = Stats::default();
    let mut stats_b = Stats::default();
    let mut done = 0;
    while done < openings {
        // 乱数で 8 手打つ (途中で終局・パスになったら作り直す)
        let mut board = BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1);
        let mut ok = true;
        for _ in 0..OPENING_PLIES {
            let mut moves = board.get_legal_move();
            if moves == 0 {
                ok = false;
                break;
            }
            for _ in 0..(rng.next() % moves.count_ones() as u64) {
                moves &= moves - 1;
            }
            board = board.put_stone(moves & moves.wrapping_neg());
        }
        if !ok || board.get_legal_move() == 0 {
            continue;
        }
        done += 1;
        for a_black in [true, false] {
            let mut stats: [Stats; 2] = Default::default();
            let d = if a_black {
                play(&board, &a, &b, &mut stats, &dump)
            } else {
                -play(&board, &b, &a, &mut stats, &dump)
            };
            let (sa, sb) = if a_black { (&stats[0], &stats[1]) } else { (&stats[1], &stats[0]) };
            stats_a.total_ms += sa.total_ms;
            stats_a.max_ms = stats_a.max_ms.max(sa.max_ms);
            stats_a.moves += sa.moves;
            stats_b.total_ms += sb.total_ms;
            stats_b.max_ms = stats_b.max_ms.max(sb.max_ms);
            stats_b.moves += sb.moves;
            diff += d;
            match d.signum() {
                1 => win += 1,
                0 => draw += 1,
                _ => lose += 1,
            }
        }
    }
    println!(
        "A={} B={} games={} A_win={win} draw={draw} A_lose={lose} A_disc_diff_sum={diff} A_ms={:.0} A_max_ms={:.0} A_moves={} B_ms={:.0} B_max_ms={:.0} B_moves={}",
        args[1],
        args[2],
        win + draw + lose,
        stats_a.total_ms,
        stats_a.max_ms,
        stats_a.moves,
        stats_b.total_ms,
        stats_b.max_ms,
        stats_b.moves
    );
}
