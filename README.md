# AGC Dynamics (AGC / Compressor / Limiter)

OBS Studio 用の音声フィルタプラグイン。マイク入力の音量変動を自動で抑え、聞き取りやすい一定レベルへ近づけます。

- AGC（自動ゲイン調整）に加え、コンプレッサーと先読みリミッターを内蔵しています（それぞれ ON/OFF 可能）。
- 音色を変える EQ やピッチ変換は含みません。
- ノイズ抑制は含みません。必要なら別のノイズ抑制フィルターを前段（フィルター一覧の先頭）に置いてください。
- 対応環境: OBS Studio 32.2.1 以上 / macOS arm64 / Windows x64

## インストール

[GitHub Releases](https://github.com/naruton999/obs-plugin_auto-gain-control/releases) から最新の zip をダウンロードして展開し、OBS を再起動します。

### macOS

`obs-plugin_auto-gain-control-macos-arm64.zip` を展開し、`obs-plugin_auto-gain-control.plugin` を `~/Library/Application Support/obs-studio/plugins/` にコピーします。

システム全体へ入れる場合は `/Library/Application Support/obs-studio/plugins/` に置きます（管理者権限が必要です）。

起動時にプラグインが読み込まれない場合は、quarantine 属性を解除してください。

```
xattr -dr com.apple.quarantine ~/Library/Application\ Support/obs-studio/plugins/obs-plugin_auto-gain-control.plugin
```

### Windows

`obs-plugin_auto-gain-control-windows-x64.zip` を展開し、`obs-plugin_auto-gain-control` フォルダを `C:\ProgramData\obs-studio\plugins\` にコピーします（OBS 33 以降）。

OBS 32.x の旧配置を使う場合は次のとおりです。

| 種類 | コピー先 |
|---|---|
| DLL | `C:\Program Files\obs-studio\obs-plugins\64bit\` |
| data | `C:\Program Files\obs-studio\data\obs-plugins\obs-plugin_auto-gain-control\` |

## 使い方

1. OBS の音声ソース（マイクなど）の「フィルタ」を開きます。
2. 「＋」から「AGC Dynamics (AGC / Compressor / Limiter)」を追加します。
3. プリセットを選び「プリセットを適用」で反映するか、各スライダーで調整します。
4. 並び順は、ノイズ抑制を先頭、ボイスチェンジャーを使う場合はその後に置きます。
5. 内蔵リミッターが ON のときは、OBS 標準の「リミッター」は追加せず、本フィルターを最後にします（OFF の場合は後段に OBS 標準リミッターを追加します）。

設定は OBS のシーンコレクションに保存されます。
