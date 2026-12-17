# BitReversi
JavaScript で動くリバーシ AI
https://ushiba0.github.io/BitReversi/

## コンセプト
ブラウザ上で動作する、できるだけ軽量・シンプルな実装のリバーシ AI を目指しています。Code の簡潔さが損なわれる高速化手法は採用していません。

## 使い方

| 操作 | 説明 |
| --- | --- |
| 新しい対局 | 盤面を初期化して対局を始めます。 |
| 1手戻す | 自分が打つ前の局面に戻します（検討モードでは 1 手ずつ）。 |
| ヒント | 対局中、各マスの評価値を表示し、最善手を明るく表示します。 |
| 評価値グラフ | 対局中の評価値の推移を折れ線で表示します。普段は折りたたまれていて、タップで開きます。AI が考えるたび（ヒント・検討も含む）に記録し、対局ではあなた視点、検討では黒視点で描きます。 |
| 強さ | 入門〜最強の 8 段階。例えば「上級（序盤4手・終盤12手読み）」は、残り 12 マスから終局まで読み切ります。「最強」は AI が打つとき残り 20 マスから読み切り、ヒント・検討で全部の手の値を読み切るのは残り 18 マスからです。 |
| 枝刈り | Multi-ProbCut を使うか選びます（既定は使う）。使うと上級+以上で中盤を 1 手深く読みます。かかる時間は使わない場合とほぼ同じで、少し強くなります。強さと一緒にブラウザに保存されます。 |
| あなた | 黒（先手）か白（後手）かを選びます。強さと一緒にブラウザに保存されます。 |
| モード | 対局 / 検討（評価値を常に表示）/ 盤面編集 |
| 棋譜 | `f5d6c3...` 形式で記録します。コピー、共有リンク（`?kifu=...`）、貼り付けての読み込みができます。読み込んだ棋譜は検討モードで開き、「1手戻す」で 1 手ずつさかのぼれます。 |

盤面編集では、マスをタップするたびに「空 → 黒 → 白 → 空」と切り替わります。「黒番で対局開始」「白番で対局開始」で、その局面から対局を始めます。編集した局面からの共有リンクには開始局面 (`pos=`) も含まれます。

## ビルド
[Rust](https://www.rust-lang.org/) と [wasm-pack](https://github.com/rustwasm/wasm-pack) が必要です。
```
cd bitreversi/
source build.sh
```
`bitreversi/pkg/` に Wasm が生成されます（リポジトリには含めていません）。リポジトリのルートで静的サーバーを起動して `index.html` を開きます。
```
npx http-server .
```

### テスト
```
cd bitreversi/ && cargo test --release   # 着手生成 (perft)・中盤探索・終盤読み・評価関数
node --test tests/*.test.mjs             # 棋譜変換・評価値グラフ (Wasm のビルド後)
```

### 終盤読みのベンチマーク
`bench/endgame_positions.txt` の局面 (空き 14〜22 を各 4 局面) で、全合法手の読み切りにかかる時間と探索ノード数を測ります。
```
cd bitreversi/ && cargo run --release --example endgame_bench -- 20   # ネイティブ (空き 20 以下)
node bench/endgame_wasm.mjs 20                                        # Wasm (ビルド後、リポジトリのルートで)
```

AI が打つときの読み切り (最善手だけを正確に読む) は `--best` で測れます。`bench/endgame_play_positions.txt` (対局から取った空き 20・22・24 を各 30 局面) も使えます。
```
cd bitreversi/ && cargo run --release --example endgame_best_bench -- 22   # ネイティブ (全手・最善手だけ・勝ち負けだけ)
node bench/endgame_wasm.mjs 24 --best --file=bench/endgame_play_positions.txt   # Wasm
```

### 中盤探索のベンチマーク
`bench/midgame_positions.txt` の局面 (自己対局 4 局から空き 52〜23 の 28 局面) で、全合法手を指定の深さで読む時間と探索ノード数を測ります。
```
cd bitreversi/ && cargo run --release --example midgame_bench -- 4 6 8   # ネイティブ (深さ 4・6・8)
node bench/midgame_wasm.mjs 4 6 8                                        # Wasm (ビルド後、リポジトリのルートで)
node bench/midgame_wasm.mjs 8 9 --probcut                                # Wasm、Multi-ProbCut あり
```

### Multi-ProbCut の係数と効果
係数は、乱数を混ぜた自己対局の局面を深さ 0〜10 で読んだ値から、深さの組と空きマス数の区間ごとに「深い読みの値 ≒ a × 浅い読みの値 + b」を当てはめて求めています。
```
cd bitreversi/ && cargo run --release --example mpc_data -- 250 1 > /tmp/mpc1.csv   # データ作り (種を変えて何回か)
python3 bench/mpc_fit.py /tmp/mpc*.csv                                            # 係数 (src/probcut.rs の表)
cargo run --release --example mpc_bench -- 8 150      # 深さ 8 で ProbCut なし・ありの時間と選ぶ手の違い
```

### 対局で強さを比べる
設定の違う 2 つの AI を、乱数で 8 手打った序盤から黒白入れ替えて対局させます (`examples/engine_match.rs` の説明を参照)。
```
cd bitreversi/ && cargo run --release --example engine_match -- d9:l20:best:pc1 d8:l18:all:pc0 25 1
```

### 序盤の対称平均のベンチマーク
決まった乱数で打ち進めた 8 局の 0〜14 手目の局面で、全合法手を読む時間を「平均なし」と「平均あり」で比べます。
```
cd bitreversi/ && cargo run --release --example opening_bench -- 6 8   # ネイティブ (深さ 6・8)
```

### CI と公開
`.github/workflows/ci.yml` が push と Pull Request ごとにテストと Wasm のビルドを行い、main への push 時には GitHub Pages に公開します。公開するには、リポジトリの Settings > Pages で Source を「GitHub Actions」にしてください。

## 使用している技術

## フロントエンド
Vue.js + Wasm (Rust) を使用しています。Wasm は石を返す・合法手を求める・評価値を計算する機能を担います。
Vue はバージョンを固定した本番ビルドを `vendor/` に同梱しています。

AI の探索と評価データの読み込みは Web Worker (`ai_worker.mjs`) で行うので、思考中も画面は固まりません。評価データの読み込み中でも先に打ち始められます。思考中に「新しい対局」や「1手戻す」を押すと、Worker を作り直して探索を打ち切ります。

### 盤面表現
**Bitboard**: 盤面を `u64` の変数 2 つで表現します。石の反転・合法手の生成はビット演算で行っています。

### 評価関数
Logistello で使用されている石の配置でのパターン評価を使用しています。
v0.1.1 では 10 通りのパターン x 10 段階のフェーズで 100 通りの Vec\<f32> を格納しています。
学習したデータはある程度量子化 + Gzip 圧縮した状態で保存しており、ファイルは約 5.4 MB（さらに gzip で転送すると約 4.1 MB）です。

### 盤面の探索
**序盤・中盤**: シンプルな [NegaAlpha](https://ja.wikipedia.org/wiki/%E3%82%A2%E3%83%AB%E3%83%95%E3%82%A1%E3%83%BB%E3%83%99%E3%83%BC%E3%82%BF%E6%B3%95) + Move Ordering で実装しています。
**序盤の対称平均**: 序盤 (`SYMMETRIC_OPENING_MOVES` = 6 手目まで、石が 10 個以下の局面) は、盤面を 90 度ずつ回した 4 通りと、それを対角線で裏返した 4 通りの計 8 通りの盤面で全合法手を読み、各手の値を元の盤面の手に対応させて平均します (`bitreversi/src/symmetry.rs`)。置換表に前の対局の記録が残っていても、対称な局面では対称な手の評価値が必ずそろいます。`USE_REFLECTIONS` を false にすると回転 4 通りだけになります。
**終盤**: 置換表付きの [NegaScout](https://ja.wikipedia.org/wiki/Negascout) で読み切ります (`bitreversi/src/endgame.rs`)。Move Ordering は相手の打てる手が少ない順 (空きが多いうちは評価関数も加味)、空き 6 以下は置換表を使わない軽い探索、最後の 1 手は返る石の数から直接求めます。置換表は大きさ固定 (約 12 MB) です。空き 18 以上の局面では、浅い 2 手読みの値で並べます。
AI が打つときは最善手だけを正確に読みます (`endgame::solve_best`)。根の手を浅い中盤探索で並べ、最初の手だけ普通の窓で読み、残りの手は「それより良いか」だけを狭い窓で確かめるので、全部の手を正確に読むより 3〜4 倍速くなります。ヒント・検討では全部の手の値が要るので従来どおり全部読みます。
**Multi-ProbCut** (`bitreversi/src/probcut.rs`): 中盤探索で、残り深さ 3〜10 の局面を浅く (1〜4 手) 読み、その値から深く読んだ値を予想して、窓の外になるとほぼ確実なら (予想の外れ方の 1.5 倍の余裕を取って) 深く読まずに打ち切ります。空き 13 以下では使いません。

### 評価関数の教師データ
[Egaroucid の制作者の方が公開している教師データ](https://www.egaroucid.nyanyan.dev/ja/technology/train-data/)のうち 0000000.txt ~ 0000019.txt, 合計 2000 万局面のみ学習しています。 (良質な学習データを公開いただき感謝いたします。)

この手の評価関数を学習させる場合は自己学習などを用いてもっと多くの教師データを用意する必要がありますが、2000 万局面の学習でも私が全く歯が立たない程度の AI となったため、一旦自己学習の実装は保留としています。


