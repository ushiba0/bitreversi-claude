"""Multi-ProbCut の係数を求める。

`bitreversi/examples/mpc_data.rs` が出す CSV (空きマス数, 深さ 0..8 または 0..10 の値) を読み、
深さの組 (深い読み d, 浅い読み s) と空きマス数の区間ごとに
    深い値 ≒ a × 浅い値 + b
を最小二乗で当てはめ、外れ方の標準偏差 σ を求める。結果を Rust の表として出す。

    python3 bench/mpc_fit.py /tmp/mpc/*.csv
    python3 bench/mpc_fit.py --pairs 3:1,4:2,5:3,6:4,7:3,8:4 /tmp/mpc/*.csv   # 深さの組を変える
"""
import sys

import numpy as np

# 深い読みの深さ -> 浅い読みの深さ (同じ偶奇にそろえる)
PAIRS = {3: 1, 4: 2, 5: 1, 6: 2, 7: 3, 8: 4, 9: 3, 10: 4}
# 空きマス数の区間 [lo, hi]
BUCKETS = [(14, 22), (23, 30), (31, 38), (39, 46), (47, 56)]

args = sys.argv[1:]
if args and args[0] == "--pairs":
    PAIRS = {int(d): int(s) for d, s in (p.split(":") for p in args[1].split(","))}
    args = args[2:]

rows = []
for path in args:
    with open(path) as f:
        for line in f:
            parts = line.strip().split(",")
            if len(parts) >= 10:
                rows.append([int(x) for x in parts] + [None] * (12 - len(parts)))
full = np.array(rows, dtype=object)
print(f"// 局面数 {len(full)} (深さ 10 まであるもの {sum(r[11] is not None for r in rows)})", file=sys.stderr)


def having(d):
    """深さ d の値がある行だけを数値の配列にする。"""
    return np.array([r[: d + 2] for r in rows if r[d + 1] is not None], dtype=float)



print("const TABLE: [[(f32, f32, f32); %d]; %d] = [" % (len(BUCKETS), len(PAIRS)))
for d, s in PAIRS.items():
    data = having(d)
    cells = []
    for lo, hi in BUCKETS:
        sel = data[(data[:, 0] >= lo) & (data[:, 0] <= hi)]
        x = sel[:, 1 + s].astype(float)
        y = sel[:, 1 + d].astype(float)
        a, b = np.polyfit(x, y, 1)
        sigma = float(np.std(y - (a * x + b)))
        corr = float(np.corrcoef(x, y)[0, 1])
        print(f"// d={d} s={s} 空き{lo}-{hi}: n={len(sel)} a={a:.3f} b={b:.2f} σ={sigma:.2f} 相関={corr:.3f}", file=sys.stderr)
        cells.append(f"({a:.3f}, {b:.2f}, {sigma:.2f})")
    print(f"    // depth {d} (浅い読み {s})")
    print("    [" + ", ".join(cells) + "],")
print("];")

# 参考: 浅い読みの深さを変えたときの σ
print("// 参考 (全区間): d, s, σ", file=sys.stderr)
for d in range(2, 11):
    data = having(d)
    for s in range(0, d):
        x = data[:, 1 + s].astype(float)
        y = data[:, 1 + d].astype(float)
        a, b = np.polyfit(x, y, 1)
        print(f"//   d={d} s={s} σ={np.std(y - (a * x + b)):.2f}", file=sys.stderr)
