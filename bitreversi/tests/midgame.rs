//! 中盤探索 (`Algo::Ids`) のテスト。評価関数の重みを読み込むので、重みを書き換える単体テストとは
//! 別のプロセスになる結合テストにしている。

use std::sync::{Mutex, Once};

use bitreversi::bitboard::{Algo, BitBoard, BoardState};

const INITIAL_BLACK: u64 = 0x0000_0008_1000_0000;
const INITIAL_WHITE: u64 = 0x0000_0010_0800_0000;

/// 置換表は共有なので、テストを 1 つずつ動かす。
static LOCK: Mutex<()> = Mutex::new(());

fn load_weight() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let weight = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../weight_data.txt")).unwrap();
        bitreversi::eval::import_weight(&weight).unwrap();
    });
}

fn clear_tables() {
    bitreversi::table::cache_clear();
    bitreversi::midgame::clear_table();
    bitreversi::endgame::clear_table();
}

/// 定義どおりの素朴な depth 手読み (置換表も枝刈りもなし)。
/// 空き 6 以下は読み切り、残り深さ 0 は評価関数、パスは深さを減らさない、終局は石数差。
fn plain_search(board: &BitBoard, depth: u32) -> i32 {
    if 64 - board.count_stones() <= 6 {
        return board.nega_alpha(-64, 64);
    }
    if depth == 0 {
        return board.get_eval();
    }
    match board.get_board_state() {
        BoardState::End => board.diff(),
        BoardState::Pass(next) => -plain_search(&next, depth),
        BoardState::Next => board.expand().iter().map(|child| -plain_search(child, depth - 1)).max().unwrap(),
    }
}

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

/// 中盤探索の値が、素朴な depth 手読みと一致する。黒番・白番・パス・途中終局・読み切りへの切り替えを含む乱数局面で確かめる。
#[test]
fn search_matches_plain_search() {
    let _guard = LOCK.lock().unwrap();
    load_weight();
    let mut seed = 0x2545_f491_4f6c_dd1d;
    let mut checked = 0;
    for empties in (7..=56).step_by(3) {
        for depth in 1..=4 {
            for _ in 0..4 {
                let Some(board) = random_position(&mut seed, empties) else {
                    continue;
                };
                clear_tables();
                let got = board.iterative_deepening_search(-0xff, 0xff, depth);
                assert_eq!(got, plain_search(&board, depth), "{} depth {depth}", board.convert_to_string());
                checked += 1;
            }
        }
    }
    assert!(checked > 200);
}

fn cell(bit: u64) -> String {
    let i = 63 - bit.trailing_zeros();
    format!("{}{}", (b'a' + (i % 8) as u8) as char, i / 8 + 1)
}

/// `bench/midgame_positions.txt` のいくつかの局面で、全合法手の評価値が高速化前の実装の結果と同じ。
#[test]
fn matches_results_before_speedup() {
    let _guard = LOCK.lock().unwrap();
    load_weight();
    // 高速化前の実装で求めた値。並びは評価値の高い順、同点はマス名の順。
    let expected = [
        (
            "23c1f020600,c0900,-1",
            4,
            "h8:47 f3:43 g4:42 d3:37 e3:35 h4:35 f8:35 c3:34 g8:30 b3:28 h6:-11",
        ),
        (
            "20307cec000000,4c0010f01000,1",
            4,
            "e6:-3 e7:-5 a4:-6 a3:-8 d2:-9 e2:-9 a2:-12 a7:-12 d8:-13 c7:-14 f2:-15 g3:-17 e8:-17 b2:-22 g2:-24 b7:-28",
        ),
        (
            "7c1c3474203c7c,3800420b0a5e0100,-1",
            4,
            "f1:6 c3:5 a5:5 b4:3 a3:1 g2:0 g8:-7 b7:-12 g1:-13 b1:-17",
        ),
        (
            "8187c7c4cc00000,10200000b0380400,-1",
            6,
            "a3:6 a7:6 f1:2 f2:1 a4:-1 g5:-2 c7:-2 g6:-3 g3:-4 g2:-13 g4:-14 a2:-16",
        ),
        (
            "f76033f9000,8088fc402f7f,-1",
            6,
            "d3:40 h4:40 c3:39 b3:35 e2:33 f2:31 b7:28 g2:24 h2:19",
        ),
    ];
    for (board_str, depth, want) in expected {
        clear_tables();
        let board = BitBoard::convert_from_str(board_str);
        let mut children = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth, false);
        children.sort_by_key(|c| (-c.eval, 63 - c.last_move.trailing_zeros()));
        let got: Vec<String> = children.iter().map(|c| format!("{}:{}", cell(c.last_move), c.eval)).collect();
        assert_eq!(got.join(" "), want, "{board_str} depth {depth}");
    }
}

/// 盤面を変換しても変わらない変換の番号 (恒等変換 0 を除く)。
fn symmetries(board: &BitBoard) -> Vec<usize> {
    use bitreversi::symmetry::transform;
    (1..8)
        .filter(|&g| transform(board.black, g) == board.black && transform(board.white, g) == board.white)
        .collect()
}

/// 序盤の対称な局面では、対称な手の評価値が一致する。前の探索の記録が置換表に残っていても変わらない
/// (変更前は、片方の手の先を深く読んだ記録が残っているとその手だけ値が変わった)。
#[test]
fn opening_evals_are_symmetric() {
    use bitreversi::symmetry::{SYMMETRIC_OPENING_MOVES, transform};
    let _guard = LOCK.lock().unwrap();
    load_weight();

    // 手数 SYMMETRIC_OPENING_MOVES 以下で、対称性のある局面を集める。
    let mut frontier = vec![BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1)];
    let mut symmetric = Vec::new();
    for _ in 0..4.min(SYMMETRIC_OPENING_MOVES) {
        let mut next = Vec::new();
        for board in &frontier {
            if !symmetries(board).is_empty()
                && !symmetric
                    .iter()
                    .any(|b: &BitBoard| b.black == board.black && b.white == board.white)
            {
                symmetric.push(BitBoard::new_with_validation(board.black, board.white, board.turn));
            }
            next.extend(board.expand());
        }
        frontier = next;
    }
    assert!(symmetric.len() >= 3, "対称な局面が少ない: {}", symmetric.len());

    for board in symmetric.iter().take(12) {
        for depth in [2, 4] {
            clear_tables();
            // 最初の合法手の先を深く読んで、置換表にその手だけの記録を残す。
            let first = &board.expand()[0];
            first.iterative_deepening_search(-0xff, 0xff, 8);

            let children = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth, false);
            let eval_of = |bit: u64| children.iter().find(|c| c.last_move == bit).unwrap().eval;
            for g in symmetries(board) {
                for child in &children {
                    assert_eq!(
                        child.eval,
                        eval_of(transform(child.last_move, g)),
                        "{} depth {depth}: {} と変換 {g} 後の手",
                        board.convert_to_string(),
                        cell(child.last_move)
                    );
                }
            }
        }
    }
}

/// 初手の 4 手は同じ評価値になる。
#[test]
fn first_moves_have_equal_evals() {
    let _guard = LOCK.lock().unwrap();
    load_weight();
    let board = BitBoard::new_with_validation(INITIAL_BLACK, INITIAL_WHITE, 1);
    for depth in [1, 2, 4, 6, 8] {
        clear_tables();
        // 前の対局で f5 から先を深く読んだ状態を作る。
        let f5 = board.expand().into_iter().find(|c| cell(c.last_move) == "f5").unwrap();
        f5.iterative_deepening_search(-0xff, 0xff, 10);
        let children = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, depth, false);
        assert_eq!(children.len(), 4);
        assert!(children.iter().all(|c| c.eval == children[0].eval), "depth {depth}: {children:?}");
    }
}

/// テストの間だけ Multi-ProbCut を使い、終わったら (失敗しても) 元に戻す。
struct ProbcutOn;
impl ProbcutOn {
    fn new() -> Self {
        bitreversi::midgame::set_probcut(true);
        ProbcutOn
    }
}
impl Drop for ProbcutOn {
    fn drop(&mut self) {
        bitreversi::midgame::set_probcut(false);
    }
}

/// 係数の表が、使う深さ・空きマス数の範囲をすべて埋めていて、使わない範囲では None になる。
#[test]
fn probcut_params_cover_search() {
    use bitreversi::probcut::params;
    for depth in 3..=10 {
        for empties in 14..=60 {
            let p = params(depth, empties).unwrap_or_else(|| panic!("depth {depth} empties {empties}"));
            assert!(p.shallow < depth && (depth - p.shallow).is_multiple_of(2), "depth {depth}");
            assert!((0.8..1.2).contains(&p.a) && p.sigma > 1.0, "{p:?}");
        }
        assert!(params(depth, 13).is_none());
    }
    assert!(params(2, 40).is_none());
    assert!(params(11, 40).is_none());
}

/// 空きが少なく ProbCut を使わない局面では、値が使わない場合と同じ。切り替えると置換表が空になる。
#[test]
fn probcut_keeps_endgame_values_and_clears_table() {
    let _guard = LOCK.lock().unwrap();
    load_weight();
    let mut seed = 0x0bad_cafe_1234_5678;
    for empties in 8..=13 {
        for _ in 0..5 {
            let Some(board) = random_position(&mut seed, empties) else {
                continue;
            };
            clear_tables();
            let off = board.iterative_deepening_search(-0xff, 0xff, 6);
            let _on = ProbcutOn::new();
            assert_eq!(bitreversi::midgame::table_len(), 0);
            assert_eq!(
                board.iterative_deepening_search(-0xff, 0xff, 6),
                off,
                "{}",
                board.convert_to_string()
            );
        }
    }
}

/// ProbCut を使って選んだ手は、使わずに読んだ値で見ても最善手とほぼ同じ (`bench/midgame_positions.txt` の全局面)。
#[test]
fn probcut_picks_nearly_best_moves() {
    let _guard = LOCK.lock().unwrap();
    load_weight();
    let positions = include_str!("../../bench/midgame_positions.txt");
    let mut total_loss = 0;
    let mut n = 0;
    for line in positions.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let board = BitBoard::convert_from_str(line.split_once(' ').unwrap().1.trim());
        clear_tables();
        let off = board.expand_children_orderby(Algo::Ids, -0xff, 0xff, 6, false);
        let chosen = {
            let _on = ProbcutOn::new();
            board.expand_children_orderby(Algo::Ids, -0xff, 0xff, 6, false)[0].last_move
        };
        let loss = off[0].eval - off.iter().find(|c| c.last_move == chosen).unwrap().eval;
        assert!(loss <= 4, "{line}: loss {loss}");
        total_loss += loss;
        n += 1;
    }
    assert!(total_loss <= n / 4, "損の合計 {total_loss} ({n} 局面)");
}
