//! 打つ手を決めるための読み切り (`endgame::solve_best`) のベンチマーク (ネイティブ)。
//! 全合法手を正確に読む方法 (`Algo::MTDf`、ヒント・検討で使う) と、最善手だけを正確に読む方法、
//! 勝ち負け (引き分け) だけを読む方法の時間を比べる。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example endgame_best_bench               # 全局面
//! cargo run --release --example endgame_best_bench -- 20 best    # 空き 20 以下、最善手だけ
//! ```
//!
//! 2 つ目の引数で方法を選ぶ: all (全手)、best (最善手だけ)、wld (勝ち負けだけ)、wldbest (勝ち負けを読んでから最善手)。省略すると 3 つとも。
//! 局面は `bench/endgame_positions.txt`。各局面の前にキャッシュを空にする。

use std::time::Instant;

use bitreversi::bitboard::{Algo, BitBoard};

const POSITIONS: &str = include_str!("../../bench/endgame_positions.txt");

fn cell(bit: u64) -> String {
    let i = 63 - bit.trailing_zeros();
    format!("{}{}", (b'a' + (i % 8) as u8) as char, i / 8 + 1)
}

fn clear() {
    bitreversi::table::cache_clear();
    bitreversi::midgame::clear_table();
    bitreversi::endgame::clear_table();
}

fn main() {
    let max_empties: u32 = std::env::args().nth(1).map(|s| s.parse().unwrap()).unwrap_or(64);
    let methods: Vec<String> = match std::env::args().nth(2) {
        Some(m) => vec![m],
        None => vec!["all".into(), "best".into(), "wld".into()],
    };
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();

    print!("| 局面 | 空き |");
    for m in &methods {
        print!(" {m} (ms) | {m} の手:値 |");
    }
    println!();
    let mut totals = vec![std::collections::BTreeMap::<u32, (f64, f64)>::new(); methods.len()];
    for line in POSITIONS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let (name, board_str) = line.split_once(' ').unwrap();
        let board = BitBoard::convert_from_str(board_str.trim());
        let empties = 64 - board.count_stones();
        if empties > max_empties {
            continue;
        }
        print!("| {name} | {empties} |");
        for (k, m) in methods.iter().enumerate() {
            clear();
            let start = Instant::now();
            let (bit, v) = match m.as_str() {
                "all" => {
                    let c = board.expand_children_orderby(Algo::MTDf, -0xff, 0xff, 0xff, false);
                    (c[0].last_move, c[0].eval)
                }
                "best" | "wld" => {
                    let (a, b) = if m == "wld" { (-1, 1) } else { (-64, 64) };
                    let r = bitreversi::endgame::solve_best(&board, a, b);
                    *r.iter().max_by_key(|x| x.1).unwrap()
                }
                "wldbest" => {
                    let r = bitreversi::endgame::solve_best(&board, -1, 1);
                    let w = r.iter().map(|x| x.1).max().unwrap();
                    let (a, b) = if w >= 1 {
                        (0, 64)
                    } else if w <= -1 {
                        (-64, 0)
                    } else {
                        (-1, 1)
                    };
                    let r = bitreversi::endgame::solve_best(&board, a, b);
                    *r.iter().max_by_key(|x| x.1).unwrap()
                }
                _ => panic!("unknown method {m}"),
            };
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let e = totals[k].entry(empties).or_default();
            e.0 += ms;
            e.1 = e.1.max(ms);
            print!(" {ms:.1} | {}:{v} |", cell(bit));
        }
        println!();
    }
    for (k, m) in methods.iter().enumerate() {
        for (empties, (sum, max)) in &totals[k] {
            println!("{m} 空き{empties}: 合計 {sum:.0} ms, 最大 {max:.0} ms");
        }
    }
}
