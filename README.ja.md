[![github]](https://github.com/usagi/tin2stl)&ensp;[![crates-io]](https://crates.io/crates/tin2stl)&ensp;[![docs-rs]](https://docs.rs/tin2stl)&ensp;[![ci]](https://github.com/usagi/tin2stl/actions/workflows/ci.yml)

[github]: https://img.shields.io/badge/github-8da0cb?style=for-the-badge&labelColor=555555&logo=github
[crates-io]: https://img.shields.io/badge/crates.io-fc8d62?style=for-the-badge&labelColor=555555&logo=rust
[docs-rs]: https://img.shields.io/badge/docs.rs-66c2a5?style=for-the-badge&labelColor=555555&logo=docs.rs
[ci]: https://img.shields.io/github/actions/workflow/status/usagi/tin2stl/ci.yml?style=for-the-badge&labelColor=555555&logo=githubactions&label=CI

[**English Documentation (README.md)**](README.md)

# `tin2stl`

**外部依存ゼロで TIN（不整三角網：Triangulated Irregular Network）を Binary / ASCII STL に変換する CLI ＆ Rust ライブラリ。`f64` 測量座標センタリングと、3D プリント直結の「水密ソリッド台座押し出し」を搭載。**

---

## `v2.0` の主な特徴

- **外部依存ゼロ ＆ `#![forbid(unsafe_code)]`**: 純粋な標準ライブラリ (`std`) のみで実装されており、1 秒未満でビルドが完了します。
- **軽量・高速な Binary STL ＆ 仕様準拠 ASCII STL 両対応**:
  - 既定でファイルサイズが約 1/5・スライサー読込が高速な **Binary STL**（`50 bytes/triangle`）を出力し、`-a` / `--ascii` 指定時は `solid ... endsolid` 完全準拠の **ASCII STL** を出力します。
  - 面積ゼロの縮退三角形を自動除外し、`NaN` 法線の発生を防止します。
- **3D プリント直結の水密ソリッド台座押し出し (`-e` / `--extrude-base <THICKNESS>`)**:
  - 測量・GIS の TIN データはそのままでは厚みゼロの「面」であるため、3D プリンターのスライサーで造形できません。`--extrude-base 2.0` を指定すると、外周および内側の穴（中庭等）の境界ハーフエッジを自動抽出し、外向き法線の垂直側壁と平坦な底面を生成して **100% 水密（2-マニフォールド）なソリッド STL** へ一発変換します。
- **GIS・測量座標の桁落ちを防ぐ `f64` 座標変換**:
  - 平面直角座標系や UTM などの大きな座標値（`X = 3,850,123.45` 等）を倍精度 `f64` のまま読み込み、`--center`（XY 原点移動）・`--zero-z`・`--scale`・`--z-scale`（高さ強調）を適用してから STL の `f32` に変換するため、単精度浮動小数点数の有効桁落ちによるガタつきが起きません。
- **4 種類の TIN / メッシュ形式を自動判別**:
  1. **1行9数値 TIN**（`x1 y1 z1 x2 y2 z2 x3 y3 z3`：空白・タブ・カンマ区切り、`#` / `//` / `;` コメント対応）
  2. **AQUAVEO ASCII `.tin`**（`TIN` / `BEGT` / `VERT` / `TRI` / `ENDT`：土木・水文分野の標準 `.tin` 形式）
  3. **Geomview `OFF`**（多角形フェースの自動ファン三角形分割対応）
  4. **Wavefront `OBJ`**（`v` / `f` サブセット）
- **Windows エクスプローラーでの複数ファイル D&D ＋ 標準入出力パイプ**:
  - Windows で 1 つまたは複数の `.tin` ファイルを `tin2stl.exe` にドラッグ＆ドロップするだけで、同じフォルダに `<元ファイル名>.stl` が生成されます。また `tin2stl - -o -` でパイプ処理も可能です。

---

## インストール

```sh
cargo install tin2stl
```

Rust ライブラリとして利用する場合：

```toml
[dependencies]
tin2stl = "2.0"
```

---

## 使い方（CLI）

```text
USAGE:
    tin2stl [OPTIONS] <INPUT.tin>...
    tin2stl [OPTIONS] - [-o <OUTPUT.stl>]

OPTIONS:
    -o, --out <PATH>               出力 STL パス (`-` で標準出力、省略時は `<INPUT>.stl`)
    -b, --binary                   コンパクトな Binary STL で出力 (既定)
    -a, --ascii                    テキスト形式の ASCII STL で出力 (`solid ... endsolid`)
    -n, --name <NAME>              ソリッド名 / ヘッダー名 (省略時は入力ファイル名)
    -c, --center                   f64 精度のまま水平 `(X, Y)` の中心を `(0, 0)` に移動
        --zero-z                   最小標高 `min_z` が `0.0` になるよう高さ方向をシフト
    -s, --scale <FACTOR>           全体の等方スケール倍率 (既定: `1.0`)
    -z, --z-scale <FACTOR>         高さ (`Z`) の強調倍率 (既定: `1.0`)
        --orient-up                法線の Z 成分が負の三角形を反転して上向き (`+Z`) に揃える
    -e, --extrude-base <THICKNESS> 2.5D 地形面から指定厚みの台座を押し出し、水密ソリッド化する
        --keep-degenerate          面積ゼロの縮退三角形を除外せず保持する
    -q, --quiet                    stderr への集計ログ出力を抑制
    -h, --help                     ヘルプを表示
    -V, --version                  バージョンを表示
```

### 実行例

```sh
# 1. もっともシンプルな変換 (`terrain.tin.stl` を Binary STL で出力):
tin2stl terrain.tin

# 2. 測量 TIN を 3D プリント可能な地形模型 STL に一発変換:
#    f64 原点センタリング + 最低標高ゼロ化 + 縮尺 0.1倍 + 起伏 2倍強調 + 厚さ 2mm の台座ソリッド化
tin2stl survey_utm.tin --center --zero-z --scale 0.1 --z-scale 2.0 --extrude-base 2.0 -o print_ready.stl

# 3. テキストエディタで確認しやすい ASCII STL を出力:
tin2stl terrain.tin --ascii -o terrain_ascii.stl
```

---

## ライセンス

- [MIT](LICENSE) © [USAGI.NETWORK / Usagi Ito](https://usagi.network/)
