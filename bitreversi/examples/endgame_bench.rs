//! 終盤読み切りのベンチマーク (ネイティブ)。アプリが終盤に使うのと同じ `Algo::MTDf` で、
//! 全合法手の評価値を完全読みで求める時間と探索ノード数を測る。
//!
//! ```
//! cd bitreversi/
//! cargo run --release --example endgame_bench          # 全局面 (空き 22 まで)
//! cargo run --release --example endgame_bench -- 18    # 空き 18 以下だけ
//! ```
//!
//! 局面は `bench/endgame_positions.txt`。各局面の前にキャッシュを空にする。
//! 最後の列は各合法手の評価値で、高速化の前後で結果が変わらないことの確認に使う。
//! Wasm 版は `bench/endgame_wasm.mjs`。

use std::sync::atomic::Ordering;
use std::time::Instant;

use bitreversi::bitboard::{Algo, BitBoard};
use bitreversi::{minimax, table};

const POSITIONS: &str = include_str!("../../bench/endgame_positions.txt");

/// 1 bit だけ立った u64 をマス名 (a1〜h8) にする。最上位 bit が a1。
fn cell(bit: u64) -> String {
    let i = 63 - bit.trailing_zeros();
    format!("{}{}", (b'a' + (i % 8) as u8) as char, i / 8 + 1)
}

fn main() {
    let max_empties: u32 = std::env::args().nth(1).map(|s| s.parse().unwrap()).unwrap_or(64);
    let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
    bitreversi::eval::import_weight(&weight).unwrap();

    println!("| 局面 | 空き | 時間 (ms) | ノード数 | 評価値 (手:値) |");
    println!("| --- | ---: | ---: | ---: | --- |");
    let mut total_ms = 0.0;
    let mut total_nodes = 0u64;
    for line in POSITIONS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let (name, board_str) = line.split_once(' ').unwrap();
        let board = BitBoard::convert_from_str(board_str.trim());
        let empties = 64 - board.count_stones();
        if empties > max_empties {
            continue;
        }
        table::cache_clear();
        bitreversi::endgame::clear_table();
        minimax::STAT_READ_NODES.store(0, Ordering::Relaxed);
        let start = Instant::now();
        let mut children = board.expand_children_orderby(Algo::MTDf, -0xff, 0xff, 0xff, false);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let nodes = minimax::STAT_READ_NODES.load(Ordering::Relaxed);
        children.sort_by_key(|c| (-c.eval, c.last_move));
        let evals: Vec<String> = children.iter().map(|c| format!("{}:{}", cell(c.last_move), c.eval)).collect();
        println!("| {name} | {empties} | {ms:.1} | {nodes} | {} |", evals.join(" "));
        total_ms += ms;
        total_nodes += nodes;
    }
    println!("| 合計 | | {total_ms:.1} | {total_nodes} | |");
}
