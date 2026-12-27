<p align="center">
  <a href="https://github.com/XX888QM/SpicaCut/releases/download/v0.6.12/SpicaCut-20s.mp4"><img src="assets/spicacut-20s.gif" width="324" alt="SpicaCut · Two folders, a reversed price list and two finished videos · 两组素材、倒序报价表、两条成片"></a>
</p>

<p align="center">
  <a href="https://github.com/XX888QM/SpicaCut/releases/download/v0.6.12/SpicaCut-20s.mp4"><strong>Download with sound · 下载有声原片 · 音声付き動画をダウンロード · Descargar con sonido</strong></a><br>
  MP4 · 20 s · 1080 × 1920
</p>

<h1 align="center"><img src="app/ui/public/spicacut.svg" width="38" alt=""> 帧穗 SpicaCut</h1>

<p align="center">
  <a href="https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg"><img src="assets/download-en.svg" alt="Download latest · macOS arm64" height="40"></a>
  <a href="https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg"><img src="assets/download-zh.svg" alt="下载最新版 · macOS arm64" height="40"></a>
  <a href="https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg"><img src="assets/download-ja.svg" alt="最新版をダウンロード · macOS arm64" height="40"></a>
  <a href="https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg"><img src="assets/download-es.svg" alt="Descargar última versión · macOS arm64" height="40"></a>
</p>

<p align="center"><strong>macOS 15+ · Apple silicon · DMG</strong> · <a href="https://github.com/XX888QM/SpicaCut/releases/latest">Installation / 安装说明 / インストール / Instalación</a></p>

<p align="center">
  <a href="https://github.com/XX888QM/SpicaCut/releases/download/v0.6.12/SpicaCut-Demo.zip"><strong>Download demo · 下载体验包 · サンプルを入手 · Descargar ejemplo</strong></a> &nbsp; ZIP · 2.4 MB<br>
  <a href="#demo">How to try it · 试剪步骤 · 試し方 · Instrucciones</a>
</p>

[English](#english) · [简体中文](#中文) · [日本語](#日本語) · [Español](#español) · [Build](#build)

**A local video editor for Apple silicon Macs.** Edit one clip by hand, ask an assistant to make a change, or turn a table and a set of folders into a batch of editable drafts.

**给一张报价表和几组素材，先试剪第一条。** 确认画面、商品和价格对得上，再继续剪其余视频。每条都能回到时间线修改。

Rust + Tauri · GPL-3.0-only

![SpicaCut editing a travel video with the timeline and MCP edit history visible](assets/editor.png)

*The right panel shows three real MCP edits to this sample project. [View the English interface](assets/editor-en.png).*

*右侧记录了外部助手的三步实际操作，包括添加五条字幕、两个标记和片尾标题。*

## English

[Download the latest Mac app](https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg) · Apple silicon, macOS 15 or later. Open the DMG and drag SpicaCut into Applications. [First launch and signature details](https://github.com/XX888QM/SpicaCut/releases/latest)

**Try two short videos without an API key.** Start with two folders of footage, one per product. Open the batch editor and paste a table in reverse order. Use the same product names in the folders and table, and include a unit in each price. Check the proposed matches, preview the first item, then confirm the rest. Each result has an editable timeline. Review the exported files in the task center.

- **Cut by hand.** Trim clips, arrange tracks, change speed, edit captions, and place titles. Make separate versions for different aspect ratios.
- **Work with an assistant.** Enter a request on the home screen and review it before sending. Configure your own Chat Completions endpoint, model and key, or copy the MCP configuration from Settings into a trusted client. Watch the action log and undo eligible changes.
- **Review before sharing.** Check for black frames, silent sections, inconsistent prices and other possible issues. Frame sampling can miss problems. Verify prices, captions and privacy-sensitive regions yourself.

Local editing needs no account or activation. Optional speech recognition and vision tools need separate local assets. The interface is available in Chinese and English. See [Build](#build) and [Data and permissions](#data-and-permissions).

## 中文

[下载最新版 Mac 应用](https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg) · 适用于搭载 Apple 芯片、运行 macOS 15 或更高版本的 Mac。打开 DMG，将「帧穗 SpicaCut」拖到「应用程序」。[首次打开与签名说明](https://github.com/XX888QM/SpicaCut/releases/latest)

**不用密钥也能试剪。** 准备两个素材文件夹，每个商品一个文件夹。打开批量成片，按相反顺序粘贴两行资料，商品名和文件夹名保持一致，价格写清单位。先核对每组匹配结果，试剪第一条，确认后继续。每条都有可编辑的时间线，导出后可在任务中心逐条检查。

- **手动剪辑**　裁剪、分割、多轨编排、变速、标题和字幕都能直接编辑。同一份草稿可以另存成不同比例的版本。
- **对话剪辑**　在首页输入要求，进入对话后可先修改再发送。在设置中填写自己的 Chat Completions 兼容地址、模型名和密钥，也可从「连接 AI」复制 MCP 配置到可信的外部客户端。操作记录可查看助手做了什么，符合条件的修改可撤销。
- **检查成片**　定位黑屏、静音和不同报价等疑点。抽样可能漏检，请人工核对价格、字幕、人脸和隐私遮挡。

本地剪辑免费，无需注册或激活。听写和部分视觉功能需要另备本机资源。软件界面支持简体中文和英文。构建见 [Build](#build) 和 [打包说明](app/打包.md)。配置外部服务前请阅读[数据与授权](#data-and-permissions)。

## 日本語

[Mac 版の最新版をダウンロード](https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg) · Apple シリコン搭載の Mac、macOS 15 以降に対応。DMG を開き、SpicaCut を「アプリケーション」にドラッグしてください。[初回起動と署名について](https://github.com/XX888QM/SpicaCut/releases/latest)

**API キーなしで 2 本の動画を試せます。** 商品ごとに素材フォルダを用意し、一括編集画面に逆の順番で 2 行の表を貼り付けます。商品名をフォルダ名とそろえ、金額には単位を付けてください。対応を確認したら、まず 1 本だけ試作します。残りを作成した後も、各動画のタイムラインを編集できます。

- クリップの分割、速度調整、字幕やタイトルの編集、縦横比の異なるバージョンの作成に対応しています。
- ホーム画面に入力した指示は、送信前に編集できます。チャットにはご自身の Chat Completions 互換 API の URL、モデル名、キーを設定します。外部ツールを使う場合は、設定画面から信頼できる MCP クライアントに接続情報をコピーしてください。操作履歴を確認し、対応する変更を取り消せます。
- 書き出した動画の黒いフレーム、無音部分、価格の食い違いなどを確認できます。抜き取り検査には見落としがあるため、字幕、価格、顔や個人情報のぼかしは目視でも確認してください。

ローカル編集に登録やライセンス認証は不要です。文字起こしや一部の画像処理には別途データが必要です。画面表示は中国語と英語です。[ビルド](#build)と[データの扱い](#data-and-permissions)をご覧ください。

## Español

[Descargar la última versión para Mac](https://github.com/XX888QM/SpicaCut/releases/latest/download/SpicaCut-macOS-arm64.dmg) · Requiere un Mac con chip de Apple y macOS 15 o posterior. Abre el DMG y arrastra SpicaCut a Aplicaciones. [Primer inicio y firma](https://github.com/XX888QM/SpicaCut/releases/latest)

**Prueba dos vídeos sin clave de API.** Prepara una carpeta de material por producto. Abre el editor por lotes y pega las dos filas de la tabla en orden inverso. Usa los mismos nombres para los productos y las carpetas e incluye la unidad en cada precio. Revisa las coincidencias, prueba el primer montaje y confirma el resto. Podrás editar cada resultado en su propia línea de tiempo.

- Recorta y divide clips, ajusta la velocidad, edita títulos y subtítulos y crea versiones con distintas proporciones.
- Escribe una petición en la pantalla de inicio y revísala antes de enviarla. Configura la URL de un servicio compatible con Chat Completions, el modelo y tu clave. También puedes copiar la configuración MCP de los ajustes a un cliente de confianza. El historial muestra las acciones y permite deshacer los cambios compatibles.
- El centro de tareas ayuda a localizar fotogramas negros, silencios y discrepancias de precios. El muestreo puede pasar por alto errores. Comprueba los precios, los subtítulos y las zonas que deban ocultarse.

La edición local es gratuita y no requiere cuenta ni activación. La transcripción y algunas funciones de imagen necesitan recursos locales adicionales. La interfaz está disponible en chino e inglés. Consulta las secciones de [compilación](#build) y [privacidad](#data-and-permissions).

<a name="demo"></a>

## Try a batch · 试剪两条 · 一括編集 · Edición por lotes

[**SpicaCut-Demo.zip**](https://github.com/XX888QM/SpicaCut/releases/download/v0.6.12/SpicaCut-Demo.zip) · 4 JPG + 1 CSV · 2.4 MB

**Can the prices stay with the right footage if the rows are reversed?** Compare these two frames from the exported videos. The sample uses fictional rates and Chinese captions. No account or API key is needed.

**把报价表倒过来，两条片会不会标错价？** 下图截自实际导出的两条视频。示例报价为虚构数据，试剪无需注册或密钥。

<p align="center">
  <img src="assets/demo-coast.jpg" width="32%" alt="Coast · 299 元/天">
  <img src="assets/demo-forest.jpg" width="32%" alt="Forest · 199 元/天">
</p>

**English** · Unzip the kit. In **Batch videos**, choose **Product demo**, **10 seconds** and **Captions only**. Click **One per subfolder** and select `Media`. Open **Import table**, paste the CSV below and click **Apply rows (2)**. Review the first draft before confirming the second.

**中文** · 解压体验包，打开「批量成片」，选择「电商推荐」、10 秒和「只加字幕」。点「按子文件夹分组」，选中 `Media` 目录。点「导入表格」，粘贴下表或选择 `prices.csv`，再点「填入 2 行」。先试剪第 1 条，核对后再确认生成第 2 条。

**日本語** · 解凍後、英語画面の「Batch videos」で「Product demo」、10 秒、「Captions only」を選びます。「One per subfolder」で `Media` を指定し、「Import table」に下の表を貼り付けます。「Apply rows (2)」を押し、1 本目を確認してから 2 本目を作成します。料金は架空です。

**Español** · Descomprime el ZIP. En **Batch videos**, elige **Product demo**, 10 segundos y **Captions only**. Pulsa **One per subfolder** y selecciona `Media`. Pega la tabla en **Import table** y pulsa **Apply rows (2)**. Revisa el primer borrador antes de confirmar el segundo. Los precios son ficticios.

```csv
folder,name,price,features
Forest,Forest,199 元/天,松林徒步
Coast,Coast,299 元/天,滨海日落
```

**Coast → 299 元/天 · Forest → 199 元/天**

## Build

Apple silicon Mac · Xcode Command Line Tools · Rust 1.93+ · Node.js 24+ · npm · Python 3 · Tauri CLI 2

Install trusted arm64 builds of `ffmpeg` with `libx264` and `ffprobe`. Put both on your `PATH` or set `YUNXIN_FFMPEG_DIR` to their directory. Run these commands from the repository root.

请先准备支持 `libx264` 的 arm64 版 `ffmpeg` 和 `ffprobe`，加入 `PATH` 或通过 `YUNXIN_FFMPEG_DIR` 指定所在目录。以下命令在仓库根目录运行。

arm64 版 `ffmpeg`（`libx264` 対応）と `ffprobe` を `PATH` に追加し、リポジトリのルートで実行します。

Añade las versiones arm64 de `ffmpeg` con `libx264` y `ffprobe` al `PATH` y ejecuta estos comandos desde la raíz del repositorio.

```sh
cargo install tauri-cli --version '^2' --locked
npm ci --prefix app/ui
(cd app/src-tauri && APPLE_SIGNING_IDENTITY=- cargo tauri build --config tauri.self.conf.json --bundles app)
```

The default output is `app/src-tauri/target/release/bundle/macos/帧穗 SpicaCut.app`. This local build uses an ad hoc signature. Features that load a signed inference runtime, including some face masking and background removal modes, may be unavailable. See [macOS packaging](app/打包.md) for the signing and runtime requirements.

上述命令生成临时签名的本机试用包。部分人脸打码和抠像功能需要另配运行库及签名，详见[打包说明](app/打包.md)。程序标识和草稿目录沿用旧版本。升级前请备份重要草稿，在同一套数据上一次只运行一个版本。

このローカルビルドはアドホック署名です。一部の顔ぼかしと背景除去には追加のランタイムと署名が必要です。旧版とデータを共有するため、更新前にバックアップしてください。

La compilación local usa una firma ad hoc. Algunas funciones de desenfoque facial y recorte requieren un entorno de ejecución firmado. Haz una copia de seguridad antes de actualizar, ya que se comparte la carpeta de proyectos con versiones anteriores.

### Development

```sh
sh app/src-tauri/scripts/sidecars.sh
(cd app/src-tauri && cargo tauri dev)
```

```sh
./check-all.sh
./check-all.sh --bundle
```

[Quick checks](check-all.sh) validate the version, bundled media, TypeScript and Cargo manifests. The `--bundle` option also builds the macOS app and checks its ad hoc signature and version. Run either command from the repository root after installing the dependencies above.

安装依赖后，在仓库根目录执行 `./check-all.sh` 检查版本、内置素材、前端类型和 Rust 清单。执行 `./check-all.sh --bundle` 还会编译 macOS 应用，核对临时签名和版本号。

依存関係のインストール後、`./check-all.sh` でバージョン、素材、型、Cargo 設定を確認できます。`./check-all.sh --bundle` はアプリをビルドし、署名とバージョンも確認します。

Tras instalar las dependencias, `./check-all.sh` comprueba la versión, los recursos, los tipos y los manifiestos de Cargo. `./check-all.sh --bundle` también compila la aplicación y verifica su firma y versión.

## Data and permissions

**English** · You choose the service. Requests can include your conversation, relevant draft details and public brand copy. Preview frames require separate permission and may contain identifiable people. The endpoint may charge for usage. Use HTTPS for remote connections. HTTP is limited to loopback. Give [MCP or MEP access](crates/mcp/接入.md) only to a client you trust. Local voice extensions run code on your computer and require separate approval.

**中文** · 对话由你配置的服务处理，可能包含聊天内容、相关草稿信息和品牌公开文案。预览帧需单独授权，画面可能含有未遮挡的人脸。第三方可能按用量收费。远端使用 HTTPS，HTTP 仅限本机回环。只向可信客户端开放 [MCP 或 MEP](crates/mcp/接入.md)。本机扩展配音会执行你选定目录中的程序，必须另行授权。

**日本語** · 設定したサービスには会話、関連するプロジェクト情報やブランドの公開文が送られる場合があります。プレビュー画像の送信には別途許可が必要で、顔が含まれる可能性があります。外部サービスの利用料が発生する場合があります。外部接続には HTTPS を使い、MCP や MEP の操作は信頼できる相手だけに許可してください。ローカル音声拡張の実行には別途許可が必要です。

**Español** · El servicio elegido puede recibir la conversación, datos relevantes del proyecto y textos públicos de la marca. Los fotogramas pueden mostrar rostros y requieren permiso aparte. El proveedor puede cobrar por el uso. Utiliza HTTPS para conexiones remotas y concede acceso por MCP o MEP solo a clientes de confianza. Las extensiones de voz locales ejecutan código en tu equipo y requieren autorización independiente.

## License

[GNU General Public License v3.0 only](LICENSE) · GPL-3.0-only

Existing copyright notices and separate component licenses remain in effect. External models, fonts and media tools have their own terms. This repository does not grant rights to third-party media or to anyone’s likeness or voice.

保留原版权和各组件已有的许可声明。另行取得的模型、字体、媒体工具与素材按各自许可使用。使用人像和声音前请取得相应授权。

YuNet (OpenCV Zoo, `face_detection_yunet_2023mar.onnx`) · MIT · Copyright (c) 2020 Shiqi Yu
