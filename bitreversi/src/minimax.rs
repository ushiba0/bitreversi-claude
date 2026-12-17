use std::sync::atomic::{AtomicU64, Ordering};

use super::bitboard::{Algo, BitBoard, BoardState};
use super::table::{SearchInfo, cache_get, cache_insert};

pub static STAT_CACHE_HIT: AtomicU64 = AtomicU64::new(0);
pub static STAT_READ_NODES: AtomicU64 = AtomicU64::new(0);

impl BitBoard {
    /// 反復深化で search_depth 手読みした、手番側から見た評価値。実装は `midgame` モジュール。
    pub fn iterative_deepening_search(&self, alpha: i32, beta: i32, search_depth: u32) -> i32 {
        crate::midgame::search(self, alpha, beta, search_depth)
    }

    pub fn nega_alpha_eval(&self, mut alpha: i32, beta: i32, depth: u32) -> i32 {
        STAT_READ_NODES.fetch_add(1, Ordering::Relaxed);
        if depth == 0 {
            return self.get_eval();
        }

        match self.get_board_state() {
            BoardState::Next => {
                let children = self.expand_children_orderby(Algo::EvalLight, 0, 0, 0, false);

                for child in children {
                    let eval = -child.nega_alpha_eval(-beta, -alpha, depth - 1);
                    alpha = std::cmp::max(alpha, eval);
                    if alpha >= beta {
                        return alpha;
                    }
                }
                alpha
            }
            BoardState::Pass(child) => -child.nega_alpha_eval(-beta, -alpha, depth),
            BoardState::End => {
                let diff = self.diff();
                // この探索で勝敗が付いた場合は石数差にボーナスを加える
                match diff {
                    ..0 => diff - 0xff,
                    0 => 0,
                    1.. => diff + 0xff,
                }
            }
        }
    }

    pub fn nega_alpha(&self, mut alpha: i32, beta: i32) -> i32 {
        STAT_READ_NODES.fetch_add(1, Ordering::Relaxed);
        match self.get_board_state() {
            BoardState::Next => {
                let children = match 64 - self.count_stones() {
                    0..5 => return self.nega_alpha_last4(alpha, beta),
                    // 5..8 => self.expand_children_orderby(Algo::Moves, 0, 0, 0, false),
                    5..8 => self.expand_move_ordering(Algo::Moves, 0),
                    _ => self.expand_children_orderby(Algo::Eval, 0, 0, 0, false),
                };
                for child in children {
                    let eval = -child.nega_alpha(-beta, -alpha);
                    alpha = std::cmp::max(alpha, eval);
                    if alpha >= beta {
                        return alpha;
                    }
                }
                alpha
            }
            BoardState::Pass(child) => -child.nega_alpha(-beta, -alpha),
            BoardState::End => self.diff(),
        }
    }

    /// 終盤 4 手専用の NegaAlpha 関数。
    /// - Vec<> 不使用 (heap memory を使用しない)
    /// - Move Ordering なし
    ///
    /// 偶数理論で簡易的に Move Ordering すると約 1% 読む Node 数が減るが、Code のシンプルさを優先して採用しない。
    fn nega_alpha_last4(&self, mut alpha: i32, beta: i32) -> i32 {
        debug_assert!(64 - self.count_stones() <= 4, "stones = {}", self.count_stones());
        STAT_READ_NODES.fetch_add(1, Ordering::Relaxed);
        match self.get_board_state() {
            BoardState::Next => {}
            BoardState::Pass(child) => return -child.nega_alpha_last4(-beta, -alpha),
            BoardState::End => return self.diff(),
        }

        //  Now state is BoardState::Next.

        let mut legal_moves = self.get_legal_move();

        while legal_moves != 0 {
            let bit = legal_moves & (!legal_moves + 1);
            legal_moves ^= bit;

            let child = self.put_stone(bit);
            let eval = -child.nega_alpha_last4(-beta, -alpha);
            alpha = std::cmp::max(alpha, eval);
            if alpha >= beta {
                return alpha;
            }
        }
        alpha
    }

    // Ref: https://ja.wikipedia.org/wiki/Negascout
    pub fn nega_scout(&self, mut alpha: i32, mut beta: i32, current_depth: u32) -> i32 {
        STAT_READ_NODES.fetch_add(1, Ordering::Relaxed);
        let mut cache_low = -0xffff;
        let mut cache_high = 0xffff;

        if let Some(cache) = cache_get(self)
            && cache.is_complete_read
        {
            STAT_CACHE_HIT.fetch_add(1, Ordering::Relaxed);
            if cache.low >= beta {
                return cache.low;
            }
            if cache.high <= alpha || cache.low == cache.high {
                return cache.high;
            }
            // Narrow down the search window.
            alpha = std::cmp::max(alpha, cache.low);
            beta = std::cmp::min(beta, cache.high);
            cache_low = cache.low;
            cache_high = cache.high;
        }

        if 64 - self.count_stones() <= 12 {
            return self.nega_alpha(alpha, beta);
        }

        let original_alpha = alpha;
        match self.get_board_state() {
            BoardState::Next => {
                let children = match current_depth {
                    0..6 => self.expand_children_orderby(Algo::Eval2, -64, 64, 2, false),
                    6..8 => self.expand_children_orderby(Algo::Eval2, -64, 64, 2, false),
                    _ => self.expand_children_orderby(Algo::Moves, 0, 0, 0, false),
                };
                let mut it = children.iter();
                let best_child = it.next().unwrap();

                let mut max = -best_child.nega_scout(-beta, -alpha, current_depth + 1);

                if beta <= max {
                    cache_insert(self, SearchInfo::new(max, cache_high, 0, true)); // Lower bound (fail high)
                    return max; // Cut!
                }
                if alpha < max {
                    alpha = max;
                }

                for child in it {
                    // Null Window Search
                    let mut v = -child.nega_scout(-alpha - 1, -alpha, current_depth + 1);
                    if beta <= v {
                        cache_insert(self, SearchInfo::new(v, cache_high, 0, true)); // Lower bound (fail high)
                        return v; // Cut!
                    }
                    if alpha < v {
                        alpha = v;
                        // Search with normal window.
                        v = -child.nega_scout(-beta, -alpha, current_depth + 1);
                        if beta <= v {
                            cache_insert(self, SearchInfo::new(v, cache_high, 0, true)); // Lower bound (fail high)
                            return v; // Cut
                        }
                        if alpha < v {
                            alpha = v;
                        }
                    }
                    if max < v {
                        max = v;
                    }
                }

                // Update cache.
                if max <= original_alpha {
                    cache_insert(self, SearchInfo::new(cache_low, max, 0, true)); // Upper bound (fail low)
                } else {
                    cache_insert(self, SearchInfo::new(max, max, 0, true)); // Exact value (complete read)
                }

                max
            }
            BoardState::Pass(child) => {
                let v = -child.nega_scout(-beta, -alpha, current_depth + 1);

                if v <= original_alpha {
                    cache_insert(self, SearchInfo::new(cache_low, v, 0, true));
                } else if v >= beta {
                    cache_insert(self, SearchInfo::new(v, cache_high, 0, true));
                } else {
                    cache_insert(self, SearchInfo::new(v, v, 0, true));
                }

                v
            }
            BoardState::End => {
                let diff = self.diff();
                cache_insert(self, SearchInfo::new(diff, diff, 0, false));
                diff
            }
        }
    }

    // ref: https://ja.wikipedia.org/wiki/MTD-f
    pub fn mtdf_with_window(&self, mut lower_bound: i32, mut upper_bound: i32) -> i32 {
        let mut g = 0i32;

        while lower_bound < upper_bound {
            let beta = if g == lower_bound { g + 1 } else { g };

            log::debug!("[mtdf] (lower, upper) = ({lower_bound}, {upper_bound}), Search window = (, {beta})");
            g = self.nega_scout(beta - 1, beta, 0);

            if g < beta {
                upper_bound = g;
            } else {
                lower_bound = g;
            }
        }
        g
    }
}
