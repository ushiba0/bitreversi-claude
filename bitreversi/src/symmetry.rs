//! 序盤の評価値を盤面の対称性にそろえる。
//!
//! 探索は置換表を局面をまたいで使い回すので、同じ形の局面でも読んだ順番や前の対局の記録によって
//! 値が少しずつ変わる (たとえば前の対局で f5 から先を深く読んでいると、初手 f5 だけ値が変わる)。
//! そこで序盤は、盤面を回転・裏返しした局面それぞれで全合法手を読み、各手の値を元の盤面の手に
//! 対応させて平均する。対称な局面では対称な手の値が必ず一致する。
//!
//! 初期局面を 90 度回すと黒白が入れ替わった配置になるので、回転 4 通りだけでは初手の 4 手のうち
//! f5 と c4、d3 と e6 の 2 組しかそろわない。そのため既定では裏返し (対角線での折り返し) も加えた
//! 8 通りを使う。`USE_REFLECTIONS` を false にすると回転 4 通りだけになる。

use std::collections::HashMap;

use crate::bitboard::BitBoard;

/// 何手目まで平均を使うか。石の数が `4 + SYMMETRIC_OPENING_MOVES` 以下の局面が対象。
pub const SYMMETRIC_OPENING_MOVES: u32 = 6;

/// 回転 4 通りに加えて、裏返した盤面の回転 4 通りも使うか。
pub const USE_REFLECTIONS: bool = true;

/// 使う変換の数。
pub const fn transform_count() -> usize {
    if USE_REFLECTIONS { 8 } else { 4 }
}

/// この局面で平均を使うか。
pub fn applies_to(board: &BitBoard) -> bool {
    board.count_stones() <= 4 + SYMMETRIC_OPENING_MOVES
}

/// 盤面を a1-h8 の対角線で折り返す (最上位 bit が a1)。
#[inline(always)]
fn flip_diagonal(x: u64) -> u64 {
    let mut x = x;
    let t = 0x0f0f_0f0f_0000_0000 & (x ^ (x << 28));
    x ^= t ^ (t >> 28);
    let t = 0x3333_0000_3333_0000 & (x ^ (x << 14));
    x ^= t ^ (t >> 14);
    let t = 0x5500_5500_5500_5500 & (x ^ (x << 7));
    x ^= t ^ (t >> 7);
    x
}

/// 盤面を 90 度回す (対角線で折り返してから上下を入れ替える)。
#[inline(always)]
fn rotate_90(x: u64) -> u64 {
    flip_diagonal(x).swap_bytes()
}

/// `index` 番目の変換 (0..8)。0..4 は 0, 90, 180, 270 度の回転、4..8 は裏返してからの回転。
pub fn transform(x: u64, index: usize) -> u64 {
    let mut y = if index >= 4 { flip_diagonal(x) } else { x };
    for _ in 0..(index % 4) {
        y = rotate_90(y);
    }
    y
}

/// 盤面の全合法手について、変換した盤面それぞれで `eval_children` を使って求めた値を平均する。
/// `eval_children` は盤面を受け取り、(着手の bit, 手番側から見たその手の評価値) の一覧を返す。
/// 戻り値は `board.expand()` と同じ順の評価値 (平均を四捨五入した整数)。
///
/// 変換すると同じ盤面になる場合 (初期局面など) は一度だけ読み、その結果を使い回す。
pub fn average_over_transforms<F>(board: &BitBoard, mut eval_children: F) -> Vec<(u64, i32)>
where
    F: FnMut(&BitBoard) -> Vec<(u64, i32)>,
{
    let mut cache: HashMap<(u64, u64), HashMap<u64, i32>> = HashMap::new();
    let mut sums: Vec<(u64, i64)> = Vec::new();
    let mut moves = board.get_legal_move();
    while moves != 0 {
        let bit = moves & moves.wrapping_neg();
        moves ^= bit;
        sums.push((bit, 0));
    }

    let n = transform_count();
    for index in 0..n {
        let key = (transform(board.black, index), transform(board.white, index));
        let values = cache.entry(key).or_insert_with(|| {
            let transformed = BitBoard::new_with_validation(key.0, key.1, board.turn);
            eval_children(&transformed).into_iter().collect()
        });
        for (bit, sum) in sums.iter_mut() {
            *sum += values[&transform(*bit, index)] as i64;
        }
    }

    sums.into_iter()
        .map(|(bit, sum)| (bit, (sum as f64 / n as f64).round() as i32))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_form_the_symmetry_group() {
        let a1 = 1u64 << 63;
        let h1 = 1u64 << 56;
        let h8 = 1u64;
        let a8 = 1u64 << 7;
        // 回転で a1 は 4 つの隅を 1 回ずつ通り、4 回で元に戻る。
        let mut corners: Vec<u64> = (0..4).map(|i| transform(a1, i)).collect();
        corners.sort();
        assert_eq!(corners, vec![h8, a8, h1, a1]);
        assert_eq!(rotate_90(transform(a1, 3)), a1);
        assert_eq!(transform(a1, 2), h8);
        // 8 通りの変換はすべて違う (非対称な形で確かめる)。
        let shape = (1u64 << 63) | (1u64 << 62) | (1u64 << 55) | (1u64 << 61);
        let mut seen: Vec<u64> = (0..8).map(|i| transform(shape, i)).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 8);
        // 石の数は変わらない。
        for i in 0..8 {
            assert_eq!(
                transform(0x0123_4567_89ab_cdef, i).count_ones(),
                0x0123_4567_89ab_cdefu64.count_ones()
            );
        }
    }

    #[test]
    fn eval_rotation_matches() {
        // eval.rs の回転と同じ向きであること。
        let b = crate::eval::EvalBoard::new(0x0000_0008_1c00_0000, 0x0000_0010_0010_0000);
        let r = b.rotate_90();
        assert_eq!(transform(b.black, 1), r.black);
        assert_eq!(transform(b.white, 1), r.white);
    }
}
