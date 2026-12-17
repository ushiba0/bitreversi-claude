//! 中盤探索のベンチマーク (ネイティブ)。アプリが中盤に使うのと同じ `Algo::Ids` で、
//! 全合法手の評価値を depth 手読みで求める時間と探索ノード数を測る。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example midgame_bench            # 深さ 4, 6, 8
//! cargo run --release --example midgame_bench -- 6 8     # 深さを指定
//! ```
//!
//! 局面は `bench/midgame_positions.txt`。各局面・各深さの前にキャッシュを空にする。
//! 最後の列は最善手とその評価値 (同点の手はマス名順で先のもの)。
//! Wasm 版は `bench/midgame_wasm.mjs`。

use std::sync::atomic::Ordering;
use std::time::Instant;

use bitreversi::bitboard::{Algo, BitBoard};
use bitreversi::{minimax, table};

const POSITIONS: &str = include_str!("../../bench/midgame_positions.txt");

/// 1 bit だけ立った u64 をマス名 (a1〜h8) にする。最上位 bit が a1。
fn cell(bit: u64) -> String {
    let i = 63 - bit.trailing_zeros();
    format!("{}{}", (b'a' + (i % 8) as u8) as char, i / 8 + 1)
}

fn main() {
    let depths: Vec<u32> = std::env::args().skip(1).map(|s| s.parse().unwrap()).collect();
    let depths = if depths.is_empty() { vec![4, 6, 8] } else { depths };
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();

    for depth in depths {
        println!("### 深さ {depth}");
        println!();
        println!("| 局面 | 空き | 時間 (ms) | ノード数 | 最善手:評価値 | 全手の評価値 |");
        println!("| --- | ---: | ---: | ---: | --- | --- |");
        let mut total_ms = 0.0;
        let mut total_nodes = 0u64;
        for line in POSITIONS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let (name, board_str) = line.split_once(' ').unwrap();
            let board = BitBoard::convert_from_str(board_str.trim());
            let empties = 64 - board.count_stones();
            table::cache_clear();
            bitreversi::endgame::clear_table();
            bitreversi::midgame::clear_table();
            minimax::STAT_READ_NODES.store(0, Ordering::Relaxed);
            let start = Instant::now();
            let mut children = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth, false);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let nodes = minimax::STAT_READ_NODES.load(Ordering::Relaxed);
            children.sort_by_key(|c| (-c.eval, 63 - c.last_move.trailing_zeros()));
            let best = format!("{}:{}", cell(children[0].last_move), children[0].eval);
            let evals: Vec<String> = children.iter().map(|c| format!("{}:{}", cell(c.last_move), c.eval)).collect();
            println!("| {name} | {empties} | {ms:.1} | {nodes} | {best} | {} |", evals.join(" "));
            total_ms += ms;
            total_nodes += nodes;
        }
        println!("| 合計 | | {total_ms:.1} | {total_nodes} | | |");
        println!();
    }
}
