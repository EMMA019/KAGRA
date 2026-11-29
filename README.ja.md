# KAGRA

**共有部品を組み合わせて、小さな 3D ブラウザゲームを量産するためのゲームエンジン。**
1 つの Rust ランタイム（`kagra-shared`、wgpu）が全ゲームをブラウザ／Android／
ネイティブで動かします。ゲームはエンジンのフォークではなく **キット**——
`KitHost` トレイトを実装した Rust 1 ファイル——と、そのワールド・マニフェスト・
使う共有部品（`game_core`）を宣言する **JSON** でできています。新しいゲームは、
先行ゲームが実証した部品の組み合わせ＋データが中心になります。

[English README](README.md) · [ゲームで遊ぶ](https://emma019.github.io/KAGRA/latest/) · [Getting started](docs/GETTING_STARTED.md) · [ゲームの作り方](docs/making_a_game.md) · [部品カタログ](docs/PARTS.md)

https://github.com/user-attachments/assets/1a1af44d-d6cc-4ea4-a05d-6f8ad6c193c2

**同じエンジンで動く city_action、最高品質ティアの描画** —
夜の街をイメージベースの環境光で照らし、柔らかい影・SSAO・TAA を、
キットのデータ宣言だけで有効にしたもの:

[動画: city_action ゲームプレイ（16 秒、MP4）](docs/media/city_gameplay_readme.mp4)

## 遊ぶ

全ゲームがブラウザで動きます（インストール不要）:

**https://emma019.github.io/KAGRA/latest/**

**Moonlit Swarm — 遊べるデモ:**
https://emma019.github.io/KAGRA/pr/249/play.html?game=survivor_arena
（このエンジンで最初に作ったタイトル。ブラウザでそのまま遊べます。
CrazyGames でも公開中）

公開中・制作中のタイトル: **Moonlit Swarm**（アリーナサバイバー、CrazyGames で
公開中）、**Diamond Days（白球デイズ）**（高校野球マネージャー）、**HOP-BEAT**
（1 ボタンリズム）、**Neon Cat**（エンドレスランナー）、**Lantern Watch**（タップ防衛）、
**Crate Tower**（1 ボタン積み上げ）、**Station Escape**（横視点プラットフォーマー）。

## クイックスタート — 全ゲームをローカルでブラウザ実行

必要なもの: Rust ツールチェーン（stable、MSRV 1.88）、Python 3.10+、
`wasm-bindgen` CLI。詳細は [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md)。

```bash
git clone https://github.com/EMMA019/KAGRA.git
cd KAGRA

bash scripts/build_wasm.sh                                   # Rust コア -> kagra-shared/www/pkg
python scripts/build_browser_preview.py --out dist/preview --require-pkg
python -m http.server -d dist/preview 8000
# -> http://localhost:8000/play.html?game=starter
#    http://localhost:8000/           (全ゲームのカタログ)
```

ページ（`play.html`）は全ゲーム共通です。パッド・音・セーブ・言語・ポーズなど
ページの振る舞いは、各ゲームのマニフェストが宣言します（ゲームごとの分岐は
ページに書きません）。

## ゲームを作る

```bash
python scripts/new_kit.py lantern_run "Lantern Run"   # テンプレートから遊べるゲームが 1 本
cargo fmt -p kagra-shared                             # 生成直後に 1 回
cargo test -p kagra-shared --lib lantern_run::
```

`new_kit.py` が Starter キットのコピー・登録・ワールド・マニフェスト・
`--check` 用 example を一括で作ります。あとは `GAME:` の印の場所
（調整値の Spec、`step_sim` のルール、`build_doc` の見た目、HUD）だけを
書き換えます。手順は [docs/making_a_game.md](docs/making_a_game.md)、
組み合わせられる部品は [docs/PARTS.md](docs/PARTS.md) にあります。

## 共有部品という考え方

エンジンの核は「ゲームプレイの部品は `game_core` に置き、JSON で宣言して、
後のゲーム全部が使い回す」ことです。フローティングスティック、コヨーテ
タイム付きのプラットフォーマーの体、シード付き出現予算の群れスポナー、
JSON 定義の敵、図形で顔を描く会話、持ち物と店、育成シムの暦そのもの、
弱点メーター付きの名前付きボス、追従して詠唱する仲間——どれも 1 本の
ゲームのために作られ、今は次のゲームが名前を挙げるだけで使える部品です。
ゲームが「他のゲームでも使える部品」を育てたら、`game_core` に移します。

素材は台帳の規則に従います: このリポジトリにコミットされる素材は CC0 か
オリジナルで、全て `assets/LEDGER.json` に記録します
（`python3 tools/asset_ledger.py check`）。例外はフォント（SIL OFL 1.1、
ライセンス文を同梱）と、OpenStreetMap 由来のデータ 1 件（ODbL 1.0）です。
一部のゲームのビルドでは、商用ライセンスのパック（Synty、Adobe Mixamo）も
使いますが、これらはこのリポジトリには**含まれず**、再配布もできません
——ツリーの外に置かれ、統合アセットパックの形でのみ出荷されます。

## リポジトリ地図

| パス | 中身 |
|---|---|
| `kagra-shared/` | Rust ランタイム: レンダラ（wgpu、WebGPU/WebGL2/ネイティブ）、セッション、全キット、`game_core` |
| `kagra-shared/src/game_core/` | 共有部品（[docs/PARTS.md](docs/PARTS.md)） |
| `kagra-shared/src/kit_host.rs` | `KitHost` トレイトと `KITS` レジストリ |
| `games/` | ゲームごとのマニフェスト JSON（`page`、`platform`、`meta`、`bundle_assets`） |
| `kagra-shared/tests/fixtures/` | 各ゲームのワールド JSON |
| `scripts/` | ビルド／プレビュー／パッケージの道具 |
| `scripts/preview_site/` | 共有ブラウザページ（`play.html`、ポータル SDK ホスト、画質段階） |
| `examples/` | キットゲームごとの `--check` スタブ＋旧 Python 系のデモ |
| `kagra/` | Python シェル: パッケージング（`distribute.py`、マニフェスト仕様）、素材ツール、旧デスクトップ系 |
| `assets/` | 台帳の下でコミットされる素材（CC0／オリジナル、フォントは OFL）＋ `LEDGER.json` |
| `tests/` | Python テスト（マニフェスト仕様、プレビュー census、ページ規則） |
| `docs/` | ガイド類 |
| `old/` | 初代エンジンのアーカイブ（`pip install kagra` の VRM デモのレンダラ） |

## ビルドとテスト

```bash
cargo fmt -p kagra-shared -- --check
cargo clippy -p kagra-shared --all-targets --locked -- -D warnings
cargo clippy -p kagra-shared --all-targets --features render --locked -- -D warnings
cargo test -p kagra-shared --locked
pip install "pytest>=7" "hypothesis==6.168.5"
pytest tests -m "not golden"
node scripts/browser_smoke.mjs dist/preview starter   # ステージ済みゲームの Chromium 起動確認（playwright が必要）
```

## AI エージェントと一緒に開発する

KAGRA は AI コーディングエージェントと組んで開発されており、リポジトリも
その前提で整えられています。[AGENTS.md](AGENTS.md) が家訓（テンプレートから
始める、部品を先に探す、ページはマニフェストを読む、テストとスクショで
ループを閉じる）、[docs/API_INDEX.md](docs/API_INDEX.md) が Python API の索引
です。人間の役割は、スマホのプレビューで遊んで「何が違うか」を言うことです。

## 旧系統

どちらもビルドとテストは回りますが、新しいゲームはここからは始めません。

- **Python / WorldPlay 系** — ワールドをデータとして持つジャンルセッション
  （`python -m kagra.play_world`、`examples/*_minimal.py`）。地図は
  [docs/AGENT.md](docs/AGENT.md)。
- **pip デモ** — 初代の「Python 数行で VRM が歌って踊る」デモ（0.1.4、PyPI）。
  [`old/`](old/README.md) にアーカイブ。

## ライセンス

コード: MIT — [LICENSE](LICENSE)。

このリポジトリにコミットされる素材は CC0 かオリジナルです（例外:
フォントは SIL OFL 1.1、OpenStreetMap 由来の地図データは ODbL 1.0）。
第三者クレジットは [CREDITS.md](CREDITS.md) と `assets/LEDGER.json`。
一部のビルドは、リポジトリに含まれず再配布もできない商用ライセンスの
パック（Synty、Adobe Mixamo）を追加で使います。旧 pip デモがダウンロードするサンプル VRM は
Alicia Solid（ニコニ立体ちゃん）© Dwango で、[利用条件](https://3d.nicovideo.jp/alicia/rule.html)
に従います。

KAGRA の名前は神岡重力波検出器（KAGRA）に由来します。
