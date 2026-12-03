# GrainTracer Manual

結晶粒界の手動トレース用ブラウザアプリ。既存の [GrainTracer](https://github.com/kana874/Grain-Tracer) の BMP 部分読み込み・画像指紋・IndexedDB 保存を流用。自動検出版とは独立し、元画像は変更しません。

## 起動

GitHub Pages を main / root に設定するか、ローカルで以下を実行します。

```sh
python -m http.server 8080
```

http://localhost:8080/ を開きます。画像指紋の SHA-256 計算に secure context (HTTPS または localhost) が必要です。

## 操作

- BMP (24/32-bit BI_RGB)、PNG、JPEG、WebP を開く。
- ペン (B)、クリック折れ線 (P、Enter または確定ボタン)、直線 (L)、線単位の削除 (E)、移動 (H)。
- ホイールでカーソル基準の拡大縮小、中ボタンで一時移動。
- 端点吸着、線色・原画像px単位の線幅、表示透明度、Undo/Redo (Ctrl+Z / Ctrl+Y)。
- JSON は元画像を含まず、同じ画像を開いてから復元。IndexedDB 自動保存は画像指紋で管理。
- SVG は原画像の座標・寸法、PNG は表示用プレビュー寸法の合成画像または透過線画像。出力は表示透明度に依存しない。

## v0.1.0 初期実装の制限

- BMP は全画像の RGBA 展開を避ける低メモリプレビュー（最大 2400 × 2400、縦横比保持）。拡大時は表示領域の BMP 原画素を部分読み込みし、最大 1600 × 1600 の詳細画像で更新します。原寸ボタンは座標倍率 100% です。表示領域が上限を超える場合は縮小します。
- PNG/JPEG/WebP はブラウザの通常デコーダを使用するため、大容量画像はメモリを消費します。これらの形式は拡大時の原画素再取得に未対応です。
- 消しゴムは線単位の削除。部分消去、線形状編集、平滑化、閉領域確認は未実装。
- TIFF、粒径測定、旧 GrainTracer のビットマスク JSON 相互変換、原寸ラスター出力、PWA オフラインキャッシュは未実装。
- 自動保存は遅延書き込みのため、終了前に JSON も保存してください。
- 自動保存はブラウザのサイトデータ削除やストレージ制限の影響を受けます。

画像データはサーバーへ送信しません。実際の顕微鏡画像での精度・大容量動作は要検証です。

## v0.2.0-alpha: VSI / ETS 実験対応

- 「VSIフォルダを開く」で .vsi と _<stem>_/stack*/frame_t*.ets を含む親フォルダを選択。複数の撮影画像・スタックは個別に一覧表示します。ETS単体も選択可。
- 8-bit RGB/グレー、単一画像面、非圧縮・JPEG・JPEG 2000のタイルを対象。JPEG 2000は同梱のApache-2.0 JavaScriptデコーダーをWeb Workerで使用し、外部CDN・アップロード不要。
- Blob.sliceでヘッダー/タイル表/必要なタイルのみ取得。ピラミッドレベル選択と128 MiBのデコード済みタイルLRUキャッシュ（ブラウザ内部メモリ等は別）。全体プレビュー最大2400 px、詳細最大1600 px。
- 画像寸法はETSヘッダー、VSIのスタックメタデータ、タイル範囲の順で取得。タイル範囲の場合は余白を含む推定寸法。VSIから原点を取得できない場合は未検証と表示。物理スケール校正は未対応。寸法・原点の正確性を実機データで確認するまでは測定用途に使わないこと。
- 16-bit、複数チャンネル面/Z/T、JPEG Lossless、特殊形式、VSI内蔵画像のみは未対応。ブラウザ実機と実際のVSI/ETSでの動作確認は未実施。
- PNGはプレビュー解像度、SVG/JSONは読み込み時の画像座標系。ETS単体とVSI組で保存キーは異なる。

参考仕様: https://openreadout.github.io/openreadout/formats/vsi.html / https://docs.aifo.dev/fastslide/formats/olympusvsi.html
JPEG 2000: https://github.com/runk/jpeg2000 (Apache-2.0; src/vendor/jpeg2000-license.txt)

### v0.2.1-alpha

フォルダ選択後に検出件数を画面上部に表示し、先頭画像を自動で開きます。複数画像は選択欄で変更でき、再試行ボタンで同じ画像を開き直せます。関連付けできなかったETSは単体候補として明示します。起動失敗や解析失敗は画面上部に表示します。実機VSIの互換性は引き続き未検証です。

### v0.2.2-alpha

GitHub Pagesでモジュール起動に失敗する環境への対策として、配布用 index.html を単一HTML（JavaScript・JPEG 2000 Workerを内包）に変更しました。ソースは src/ に保持し、変更後は Node.js で `node scripts/build.mjs` を実行して index.html を再生成します。起動エラーは可能な限り実際のエラーメッセージを表示します。実ブラウザでの起動検証は別途必要です。
