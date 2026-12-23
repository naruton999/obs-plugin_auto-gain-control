# AGC Dynamics (AGC / Compressor / Limiter) 設計仕様

| 項目 | 内容 |
|---|---|
| バージョン | 0.1.0 |
| 表示名 | `AGC Dynamics (AGC / Compressor / Limiter)` |
| 対象 OBS | 32.2.1 以上 |
| 対応 OS | macOS arm64 / Windows x64 |

## 1. 概要

マイク入力の音量変動を自動で抑え、一定の目標レベルへ近づける OBS 音声フィルター。
AGC、コンプレッサー、リミッターを 1 つのフィルターに内蔵し、コンプレッサーとリミッターは個別に ON/OFF できる。

- 音色を変える EQ、ピッチ変換、ノイズ抑制は含めない。
- ノイズ抑制は別フィルターを前段（フィルター一覧の先頭）に置く。
- リミッターを ON にした場合、OBS 標準リミッターは外す前提。
- 内部遅延はリミッターの先読み **2ms 固定**のみ（リミッター OFF 時は 0ms）。

## 2. 処理フローと音声の扱い

```
in → AGC → コンプレッサー（任意）→ リミッター（任意）→ out
```

- 入力は planar f32、1ch / 2ch、44.1kHz / 48kHz。フレーム数は可変。
- 2ch は L/R リンクの共通ゲイン（ステレオ感を保持し、Mid へダウンミックスしない）。
- パラメータはブロック先頭で反映する。
- OFF の段は処理をスキップし、状態をリセットする。
- バイパス時は入力をそのまま出力する（内部状態は継続）。切り替えは 10ms のリニアクロスフェード。
- NaN / Inf を 1 サンプルでも含むブロックは全チャンネルを 0 にし、エラーカウンタを加算する。
- 音声のタイムスタンプは変更しない。

## 3. AGC

- 検出用に 80Hz の 2 次 Butterworth ハイパスを掛ける（出力音声は濾さない）。
- 二乗平均を時定数 50ms の一次平滑で追従させ、`10 * log10(max(mean_square, 1e-20))` を dBFS とする。
- 目標ゲイン: `clamp(target_dbfs - level_dbfs, min_gain_db, max_gain_db)`。
- ゲインを下げる方向はアタック時定数、上げる方向はリリース時定数で dB 領域の一次平滑を行う。初期ゲインは 0dB。
- 無音保護:
  - 入力 RMS が `silence_threshold_dbfs` 未満の間はゲインを上げない。
  - しきい値未満が `hold_ms` 以上続いたらゲイン更新を完全に停止して保持する。
  - しきい値以上へ戻ったらカウンタをリセットし、追従を再開する。

## 4. コンプレッサー

- しきい値: `target_dbfs + comp_threshold_offset_db`（AGC の目標レベルに連動）。
- 検出用に 80Hz の 2 次 Butterworth ハイパスを掛ける（出力音声は濾さない）。
- ステレオは `max(|L|, |R|)` の共通検出・共通ゲイン。
- ピークエンベロープは、上昇をアタック時定数、下降をリリース時定数で平滑化する。
  エンベロープの dB 値は `20 * log10(max(envelope, 1e-20))`。
- ソフトニー圧縮（ニー幅 `comp_knee_db = 0` でハードニー）、`slope = 1 - 1 / comp_ratio`:
  - `over = env_db - threshold_db`
  - `over <= -knee/2`: ゲイン低減 0
  - `over >= +knee/2`: `reduction_db = slope * over`
  - それ以外: `reduction_db = slope * (over + knee/2)^2 / (2 * knee)`
- ゲインは `10^(-reduction_db / 20)`（低減 0 のとき厳密に 1.0）。
- 並列ミックス: `mix = comp_mix_percent / 100`、`出力 = 入力 * (1 - mix + mix * comp_gain)`。
- メイクアップは持たない（平均レベルはコンプ前の AGC 目標が基準）。

## 5. リミッター

- サンプルピークのみを対象とする（True Peak / インターサンプルピークは非対応）。
- 先読みは **2ms 固定**: `lookahead = max(1, round(0.002 * sample_rate))`
  （48kHz で 96 サンプル、44.1kHz で 88 サンプル）。
- ステレオは `max(|L|, |R|)` の共通検出・共通ゲイン。
- 入力音声を先読みサンプル数だけ遅延させる。
- シーリングの線形値: `ceiling = 10^(limiter_ceiling_dbfs / 20)`。
- 入力ピークを直近 `lookahead + 1` サンプルのリングに保持し、以下でゲインを決める。
  - 現在出力する遅延サンプルの必要ゲイン: `required = min(1, ceiling / peak_of_output_sample)`
  - 先読みウィンドウ内の最大ピークに対するゲイン: `lookahead_gain = min(1, ceiling / max_peak_in_window)`
- ゲイン平滑化:
  - `lookahead_gain < gain` のとき、先読み区間全体で収束する時定数（6 時定数）でアタック。
  - それ以外は `limiter_release_ms` の指数リリース。
  - 出力ゲインは `out_gain = min(gain, required)` とし、現在出力サンプルのピークがシーリングを超えないことを保証する。
- リミッター OFF 時は遅延なし・素通し。

## 6. 遅延

| 構成 | 内部遅延 |
|---|---|
| リミッター OFF | 0 サンプル（0ms） |
| リミッター ON（既定） | 48kHz で 96 サンプル（2ms）、44.1kHz で 88 サンプル |

上記に OBS の音声ブロック分（約 21ms）が別途加わる。

## 7. パラメータ

dB パラメータは OBS 標準ゲインフィルターと同じ 0.1 dB 刻みスライダーで、数値欄への直接入力は 0.01 dB 単位。
取り込み時は非有限値を既定値へ置換し範囲へクランプする。0.01 dB 単位の値を丸めない。

### AGC

| キー | 表示名 | 範囲 | 既定 |
|---|---|---|---|
| `target_dbfs` | 目標レベル | -30 〜 -6 dBFS | -18 dBFS |
| `max_gain_db` | 最大ブースト | 0 〜 +30 dB | +20 dB |
| `min_gain_db` | 最大カット | -20 〜 0 dB | -12 dB |
| `attack_ms` | アタック（ゲインを下げる速さ） | 1 〜 100 ms | 10 ms |
| `release_ms` | リリース（ゲインを上げる速さ） | 50 〜 2000 ms | 300 ms |
| `silence_threshold_dbfs` | 無音しきい値 | -70 〜 -30 dBFS | -50 dBFS |
| `hold_ms` | 無音保持時間 | 50 〜 1000 ms | 250 ms |

### コンプレッサー

| キー | 表示名 | 範囲 | 既定 |
|---|---|---|---|
| `comp_enabled` | コンプレッサーを有効にする | ON/OFF | ON |
| `comp_threshold_offset_db` | しきい値（目標レベル +） | 0 〜 +12 dB | +6 dB |
| `comp_ratio` | レシオ | 1.0 〜 10.0 | 2.5 |
| `comp_attack_ms` | アタック | 1 〜 100 ms | 10 ms |
| `comp_release_ms` | リリース | 20 〜 1000 ms | 150 ms |
| `comp_knee_db` | ニー幅 | 0 〜 12 dB | 6 dB |
| `comp_mix_percent` | ミックス（並列） | 0 〜 100 % | 100 % |

### リミッター

| キー | 表示名 | 範囲 | 既定 |
|---|---|---|---|
| `limiter_enabled` | リミッターを有効にする | ON/OFF | ON |
| `limiter_ceiling_dbfs` | シーリング | -6 〜 0 dBFS | -3.0 dBFS |
| `limiter_release_ms` | リリース | 1 〜 1000 ms | 60 ms |

### 共通

| キー | 表示名 | 範囲 | 既定 |
|---|---|---|---|
| `bypass` | バイパス | ON/OFF | OFF |

## 8. プリセット

- `presets/*.toml`（`schema_version = 1`）を読み込む。同梱プリセットは `standard`。
- セクションは `[agc]`, `[compressor]`, `[limiter]`。キーは 7 章のパラメータ名に対応する。
- 未知のフィールドと `[reference]` は無視する。
- セクションが欠けている場合は既定値で補完する。
