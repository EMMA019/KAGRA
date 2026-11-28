# Making a game

A new KAGRA game is a **kit** (one Rust file implementing `KitHost`) plus
**JSON** (its world and its manifest). The browser page is shared by every
game — you never add a per-game branch to it. This page walks through a
minimal kit end to end; the [Japanese agent guide](#日本語エージェント向け手順書)
below carries the full parts table and the ship checklist.

## 1. Generate the kit (one command)

```bash
python scripts/new_kit.py lantern_run "Lantern Run"
cargo fmt -p kagra-shared   # once: a longer slug can push a renamed line past the width
cargo test -p kagra-shared --lib lantern_run::
```

You now have a playable game — the Starter template: move with the stick,
collect stars, dodge the bouncing hazards, survive 60 seconds. The command
writes:

| File | Role |
|---|---|
| `kagra-shared/src/lantern_run.rs` | The kit (a renamed copy of `starter.rs`). This is the file you change |
| `kagra-shared/src/lib.rs` | One line: `pub mod lantern_run;` |
| `kagra-shared/src/kit_host.rs` | One line in the `KITS` registry (detect + load), above the `new_kit.py adds kits above this line` marker |
| `kagra-shared/tests/fixtures/lantern_run_world.json` | The world the page loads — the spec's defaults, baked |
| `games/lantern_run_minimal.json` | The manifest (title, bundled assets, page features) |
| `examples/lantern_run_minimal.py` | A `--check` stub (world + asset files exist) |

The game appears in the preview (`play.html?game=lantern_run`) and in CI's
browser smoke with no other edit.

## 2. The manifest

`games/<slug>_minimal.json` — the page and the packager read only this:

```json
{
  "title": "Starter",
  "icon": "assets/icons/game_placeholder.png",
  "version": "0.1.0",
  "entry": "examples/starter_minimal.py",
  "world": "kagra-shared/tests/fixtures/starter_world.json",
  "bundle_assets": ["assets/models/kenney/mini-characters/character-female-a.glb"],
  "page": {"best": true, "audio": true, "lang": true, "pause": true,
           "fixed_step": true, "blurb": "blurb.stick"}
}
```

- `bundle_assets`: every file the game needs at run time. If it is not
  listed (or in the game's asset pack), it does not exist in the browser.
- `page`: what you ask the shared page to do — best score, audio, language
  switch, pause on tab-hide, a fixed 60 Hz step, saves (`save` keeps the
  kit's `save_json()` on the device; `resume`, which needs `save`, makes
  the title offer Continue for a run in progress), `pads` (the touch
  pads: `"stick"` for a move stick only, `"none"` for none), `title`
  (the i18n key of the game's name on the page, else the manifest
  title), and more. Validated by `kagra/page_spec.py`; unknown keys are
  errors.
- Optional: `platform` (ad declarations) and `meta` (currency, earn
  formula, unlock catalog) — see [docs/PARTS.md](PARTS.md) and
  `docs/meta_core.md`.

## 3. Change only the `GAME:` parts

Inside the kit, everything you are meant to touch is marked `GAME:`:

| Place | What it is |
|---|---|
| `<Slug>Spec` | The tunables. Every field has a default, unknown keys are an error, `validate()` range-checks. The world's `game` section deserializes into this |
| `step_sim` | The rules: one fixed step. End with `core.stats.alive = false` (a loss) or `finish(true)` (a win) |
| `build_doc` | The 3D look: floor, models, camera, lights. A missing model falls back to a primitive. Every model the game may ever show is declared here once (`game_core::declare_models`) so the GPU set never changes mid-run |
| `hud` | The in-play HUD. The page draws the title and result cards |
| `state_value` | The state the page reads (`phase`, `score`, `best`, `death`, `result` are required) |

When you change spec defaults, re-bake the world fixture:

```bash
KAGRA_BAKE=1 cargo test -p kagra-shared --lib <slug>::
```

## 4. Compose shared parts instead of writing systems

The kit template already stands on `game_core` (the fixed-step driver,
run/lives/missions/result via `Core`). For anything more — a floating
stick, a platformer body, JSON enemies, a swarm spawner, dialogue, items
and shops, damage numbers, particles, stage progress — pick the part from
[docs/PARTS.md](PARTS.md) and declare it. The Japanese guide below has the
full per-part table with exact entry points.

## 5. Save / persistence

A kit that keeps progress implements `KitHost::save_json()` (return the
JSON to keep, or `None`). Declare `"save": true` in the manifest's `page`
block and the page stores it per game on the device and hands it back in
the world as `save` on the next load. Stage unlocks and records have a
ready-made part: `game_core::progress`. Rules:

- New fields in a save struct are always `#[serde(default)]` — a parse
  failure silently restarts the player's game from zero.
- The kit owns the shape; the shell owns the storage (localStorage on
  web, a file on native).

## 6. Constraints a new game must respect

- **Font subset.** The wasm build embeds subset fonts. A Japanese
  character outside the subset does not render at all. After adding
  Japanese text, run `python tools/subset_fonts.py`; the Rust font tests
  name any glyph still missing.
- **Preview census.** The staged preview site must stay under **500
  files / 80 MB** (a pytest gate). A content-heavy game ships its files
  as one asset pack (`scripts/make_asset_pack.py`) instead of loose
  files — see [docs/PUBLISHING.md](PUBLISHING.md).
- **Textures.** The renderer caps a texture side at 8192 px, and a
  model's texture is laid out once **per primitive** — merge
  multi-primitive models into one primitive before shipping, or a wide
  atlas overflows the cap and the frame renders black.
- **First occurrence.** Anything that can appear mid-run (a boss, a
  companion, an effect atlas) must be declared and resident before the
  run starts (`declare_models` / `declare_walkers`); a first appearance
  mid-run stalls play on a phone.
- **Assets.** What you commit is CC0 or original (no Quaternius),
  recorded in `assets/LEDGER.json`; fonts are OFL. Some builds also use
  commercially licensed packs that never enter the repo (see the ledger
  section of [docs/PARTS.md](PARTS.md)). `python3 tools/asset_ledger.py
  check` must say 0 errors.

## 7. Ship checklist

The short version (the full list is in the Japanese guide, §6): fmt +
clippy (with and without `render`) + `cargo test -p kagra-shared` green;
the related pytest green; `node scripts/browser_smoke.mjs dist/preview
<slug>` starts the game; title → play → result → again loops; and a human
has played it on a phone — a headless pass is not a phone pass.

---

## 日本語：エージェント向け手順書

KAGRA はスマホのブラウザで遊ぶ小さな 3D ゲームを量産するためのエンジン。
新しいゲームは **キット**（`KitHost` を実装した Rust の 1 ファイル）＋ **JSON**（ワールドとマニフェスト）。
ページ（`play.html`）は全ゲーム共通で、ゲームごとの分岐を書き足さない。

## 1. 作る（1 コマンド）

```bash
python scripts/new_kit.py lantern_run "Lantern Run"
cargo fmt -p kagra-shared   # 生成直後に 1 回（長いスラッグで改名行が幅を超えることがある）
cargo test -p kagra-shared --lib lantern_run::
```

これで遊べるゲームが 1 本できる（テンプレートの Starter: スティックで動き、星を取り、
跳ね回る敵を避けて 60 秒生き残る）。作られるもの:

| ファイル | 役割 |
|---|---|
| `kagra-shared/src/<slug>.rs` | キット本体（`starter.rs` のコピー）。ここを書き換える |
| `kagra-shared/src/lib.rs` / `kit_host.rs` | 登録（1 行ずつ。触らない） |
| `kagra-shared/tests/fixtures/<slug>_world.json` | ページが読むワールド（仕様の既定値そのもの） |
| `games/<slug>_minimal.json` | マニフェスト（タイトル、同梱素材、`page` 機能） |
| `examples/<slug>_minimal.py` | `--check`（ワールドと素材ファイルの確認） |

PR を出すと、プレビュー（`pr/<n>/play.html?game=<slug>`）と CI のブラウザ起動確認に
自動で載る。

## 2. 変える（`GAME:` の印の所だけ）

| 場所 | 中身 |
|---|---|
| `<Slug>Spec` | 調整値。全部に既定値、未知のキーはエラー、`validate` で範囲チェック |
| `step_sim` | ルール（1 固定ステップ）。終わりは `core.stats.alive = false`（負け）か `finish(true)`（勝ち） |
| `build_doc` | 3D の見た目（床、モデル、カメラ、ライト）。モデルが無いときは球に落ちる |
| `hud` | プレイ中の HUD。タイトルと結果のカードはページが描く |
| `state_value` | ページが読む状態（`phase` `score` `best` `death` `result` は必須） |

仕様の既定値を変えたら fixture を焼き直す:

```bash
KAGRA_BAKE=1 cargo test -p kagra-shared --lib <slug>::
```

## 3. 使える部品（自前で書かない）

| 部品 | 場所 |
|---|---|
| 固定ステップの駆動、ヒットストップ、スコア | `game_core::{tick_frame, Kit, Core}` |
| フローティングのスティック（着地、追従、アナログ、見た目） | `game_core::stick` |
| 走る・跳ぶ・ダッシュする体（コヨーテタイム、先行入力、すり抜け足場、動く足場） | `game_core::platform` |
| マス目の移動範囲・経路・射程（タクティクス、パズル） | `game_core::grid` |
| 物語カード・クリアカード（画面を暗くして中央にカード、見出し、本文、集計の行、点滅する「タップで」、ステージ選択の ◀ ▶） | `hud_kit::{Card, CardStyle, pick_side}`（文章の折り返しだけなら `hud_kit::wrap_text`） |
| HUD ボタンの当たり判定（描くのと同じ矩形の表で） | `hud_kit::hit` |
| ステージの解放と記録（端末に保存、最初の物語カードでステージ選択） | `game_core::progress::{Progress, Better}` + `KitHost::save_json` + マニフェストの `page.save` |
| 会話（顔は図形で描く、表情、口パク、文字送り、選択肢、フラグ、イベント。JSON） | `game_core::dialogue::{Script, Talk}` |
| 持ち物・お金・装備・ショップ（JSON のアイテム定義、スタック、装備の能力値、売買、保存） | `game_core::items::{ItemBook, Bag, Gear, Shop}` + `hud_kit::Menu` |
| 物理（横から見た箱とボール：落ちる、転がる、倒れる、積む、崩れる、爆発、眠る） | `game_core::physics2d::{World, Body, Shape}` |
| キャラの動き（待機・歩き・走り・ジャンプ、攻撃の当たるタイミング、やられ、倒れたまま。リグ付きは glTF クリップ、無しは手続きのポーズ） | `game_core::anim::{Animator, MoveSet}`（KayKit は `MoveSet::kaykit()`） |
| イージング、トゥイーン、タイマー、行って戻る動き | `game_core::tween::{Ease, Tween, Timer, ping_pong, pulse}` |
| ダメージ数字や「MISS」が場所から浮かんで消える | `game_core::floats::Floats` |
| ジャンプ以外のボタン（J/K/Shift、パッド B/X） | `KitHost::buttons` |
| カメラ（縦でも横でも範囲が収まる）、タップした物・地面 | `game_core::view::{View::frame, project, ground_at, pick}` |
| 群れの体の動き（ふわふわ、よろよろ、ぴょん、すべり、どしん。JSON で `Motion::parse`） | `game_core::motion` |
| 敵プール、空間グリッド、出現予算、シード付き乱数 | `game_core::swarm` |
| 敵の JSON 定義（歩く・飛ぶ・跳ぶ・予告） | `game_core::enemies`（`docs/enemy_kit.md`） |
| ライフ、ミッション、結果、ゲームの手触り | `game_core::{lives, missions, result, juice, feel}` |
| 角丸パネル、ゲージ、ボタン | `hud_kit::{round_panel, gauge, pill_button}` |
| 絵で描く HUD（縦持ちスマホ基準の設計キャンバス、影とグラデのパネル、つやボタン、リボン、ランク札、吹き出し、星、ゲージ） | `hud_art::{Stage, Painter}` |
| ベクター図形（多角形・曲線の塗り、太さの変わる線、グラデ、光、凸形でのクリップ、ふちのアンチエイリアス） | `vector`（`DrawList.mesh` の三角形） |
| 重ね順（ポップアップが下の文字を隠す、重なるカード） | `DrawList::layer()` |
| 四角の中だけに描く（スクロールするリスト、窓）。GPU はシザー、CPU 絵も同じ | `DrawList.clip` / `Painter::clip_layer` |
| 指で引っぱるリスト（ドラッグ、はじき、端でのびて戻る、動かないタップは選択） | `hud_art::Scroll`（`press` / `drag` / `release` / `step`） |
| 画面上でポンと出て上がる文字（「+1」「ミート E→D!」） | `hud_art::Pops` |
| 紙吹雪（点から打ち上げ、または上から降らせる。ひらひら裏返り、紙の速さで落ちて消える。時間から計算するので状態なし、同じシードは同じ絵） | `hud_art::Confetti::{burst, shower}`（`.fade(a)` でまとめて薄く） |
| 見出しの後ろの放射状の光（回る、先が消える） | `Painter::sunburst(cx, cy, r, rays, turn, color)` |
| 動かないベクター絵を一度だけ画像に焼く（観客、建物、コマの並んだシート）。毎フレームは三角形 2 枚 | `image2d::bake(&list, w, h)` |
| スプライトシートのコマ（左上から順、番号は折り返し） | `Painter::image_frame(pic, cols, rows, frame, rect, tint)` |
| レーダーチャート（軸ごとのラベル、4 段の目盛り、複数チームを半透明で重ねる） | `Painter::radar(cx, cy, r, &labels, &[(&values, color)])` |
| 場面転換（フェード、カーテン、アイリス。帯のタイトルつき）。画面はすぐ切り替えて、上から開く | `hud_art::Transition::open(Wipe::Curtain, secs, color, "試合の日！")` |
| 線画の顔（表情 8 種、帽子・髪型 8 種・ユニフォーム、キャッシュ） | `game_core::portrait::{Face, Expr, Outfit, draw}` |
| 全身のちびキャラ（顔は portrait、体はベクター。立ち・構え・走り・投球・スイング・捕手・バンザイ・礼、正面と背中、背番号） | `game_core::chibi::{draw, Pose, Facing, Kit}`（見本: `cargo run -p kagra-shared --example chibi_sheet`） |
| 3D のちびキャラ（球・箱・円柱のトゥーン、輪郭線つき。2D の chibi と同じ Pose と Kit、左投げは鏡、遠くは軽い版。投げる手とバットの先の位置。`Pose::Bow(d)` で礼、`.glove(false)` で素手） | `game_core::chibi3d::{build, Figure, Detail, throwing_hand, bat_tip}`（見本: `cargo run -p kagra-shared --features render --example chibi3d_sheet`） |
| 3D の小物をアニメ調に（陰が 2 段、黒い輪郭線） | `WorldProp::toon = true`、太さと陰の濃さは `WorldDoc::{toon_outline, toon_shade}` |
| ベクターで描いて焼いた絵を 3D の床や看板に貼る（同じ絵の小物はメッシュ 1 つを共有） | `prop.texture = Some(image2d::texture_spec(pic))` |
| スコアボードと下のパネルの間の帯にだけ 3D を見せるカメラ、2 つのカメラの間をすべらせる | `View::in_band(y0, y1)` / `View::lerp` |
| 自分で光る小物（`emissive`）は 0.3 まで。超えると光の帯あつかいで手前に描かれ、影も落とさない | `WorldProp::emissive` |
| PNG の絵を HUD に貼る（一度登録、アトラスにまとめて GPU で描画、前後の図形と同じ順番。9 分割の枠、はみ出しを切る cover） | `image2d::register_png` → `Painter::{image, image_part, image_cover, nine_slice}` |
| GPU なしで HUD を PNG に（レビュー、CI） | `raster2d::picture(&list, w, h).save_png(path)` |
| 出すモデルを最初に宣言（途中で出る・消えるモデルでカクつかない） | `game_core::declare_models` |
| 角丸・円・リング | `Quad::round` / `Quad::circle` / `Quad::ring` |
| 数字・タイトル用の書体 | `TextQuad::with_face(TextFace::Display)`（Cinzel） |
| コイン、ショップ、デイリー | マニフェストの `meta`（`docs/meta_core.md`） |
| 広告枠 | マニフェストの `platform` |
| 画質段階 | `KitHost::supports_quality_tiers` と `quality_hints` |

## 4. ページの機能はマニフェストで頼む

`games/<slug>_minimal.json` の `page`（`kagra/page_spec.py` が検証）:

```json
"page": {"best": true, "lang": true, "pause": true, "fixed_step": true, "blurb": "blurb.stick"}
```

`audio`、`title`（ページに出すゲーム名の i18n キー。言語ごとの名前）、`save`（`KitHost::save_json` の進み具合を端末に保存）、`resume`（`save` が途中の一周のゲーム向け: タイトルが「つづきから」になり、確認してから消す「はじめから」が出る）、`pads`（タッチパッドの選択: `"stick"`＝移動スティックのみ、`"none"`＝なし）、`one_button`、`music_sync`、`revive`、`direct`、`tagline`、`theme`、
`default_quality`、`quality_words`、`url_params` もある。`play.html` に
ゲーム名やジャンルで分岐を書かない（`tests/test_page_spec.py` が止める）。

APK を本編にするなら、マニフェストに `title_ja`（日本語の端末のランチャー名）と
`icon_layers`（adaptive icon の前と後ろの層）を足す。絵はコードで描ける
（`diamond_days::art::icon`。型の円からはみ出さないことをテストが見て、`KAGRA_ICON=assets/icons` で PNG を書く）。
電話の戻るボタンは `Back` キー（`session::BACK_KEY`）で来る。上に開いた画面は
`on_key` で閉じて `true` を返す。何もしなければシェルが一時停止にする
（[`docs/distribution.md`](distribution.md)）。

## 5. 素材

- リポジトリにコミットする素材は CC0 かオリジナルだけ。Quaternius は使わない。有料素材は先にオーナーに聞く。フォントは OFL。ビルドによっては、リポジトリに入れない商用ライセンスのパック（Synty、Mixamo 等）を repo 外から使うことがある（[docs/PARTS.md](PARTS.md) の台帳の節）。
- 足したら台帳（`assets/LEDGER.json`）に記録し、`python3 tools/asset_ledger.py credits --write`
  と `python3 tools/asset_ledger.py check`（0 errors）。
- モデルは同梱素材から（`assets/models/kenney/...`）。マニフェストの `bundle_assets` に足す。
- フォントは OFL。日本語の新しい漢字を使ったら `python tools/subset_fonts.py`
  （テストが教えてくれる）。

## 6. 出荷チェック表

PR を「出せる」と言う前に全部確認する。

- [ ] `cargo fmt -p kagra-shared -- --check` / `cargo clippy ... -D warnings`（render あり・なし）/ `cargo test -p kagra-shared`
- [ ] `pytest tests -m "not golden"` の関係する所、`python examples/<slug>_minimal.py --check`
- [ ] ブラウザ起動確認: `node scripts/browser_smoke.mjs dist/preview <slug>`（CI でも走る）
- [ ] タイトル → プレイ → 結果 → もう一回 が回る。ベストが残る。一時停止できる
- [ ] 最初の 10 秒で遊び方が分かる（タイトルの説明文、`page.blurb`）
- [ ] モデルの組が途中で変わらない（`declare_models` と、プレイ中に `gpu_mesh_key` が変わらないテスト）
- [ ] スマホで 60 fps 近い（`?dev=1` の計測。Pixel 10 などの PowerVR は 1.5 倍で描く）
- [ ] 日本語と英語の両方で文字が欠けない
- [ ] APK: アイコンと名前（`icon_layers`、`title_ja`）、戻るボタンで落ちない
- [ ] 圧縮後の読み込みが 3 MB 前後に収まる
- [ ] 素材の台帳とライセンスチェックが緑
- [ ] スマホで触った人の感想をもらった（プレビューのリンクを渡す）
