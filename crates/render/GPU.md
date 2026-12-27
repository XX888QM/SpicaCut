# render 的 GPU 约定（A10 定，A11 文字、A12 特效、A13 导出、A14 预览都照这个）

## 版本和设备

- **wgpu 31.x**（现在 31.0.1，MIT/Apache-2.0），着色器一律 WGSL。各 crate 的 `Cargo.toml` 都写 `wgpu = "31"`，不要另开版本，否则纹理没法互传。
- 设备：`Gpu::new()` 开一个不带窗口的高性能 GPU（`Backends::PRIMARY`：Mac 上 Metal，Windows 上 DX12/Vulkan），limits 直接要显卡自己的上限（8K 素材要 > 8192 的纹理边长）。不开任何额外 feature，所以别的模块也别依赖额外 feature。
- **整个程序只开一个 `Gpu`**，`clone()` 着用（里面是引用计数）。预览窗口（Tauri）自己开了设备的话，用 `Gpu::from_device(device, queue)` 包进来，大家用同一个设备，纹理才能直接给来给去。
- 合成器 `Compositor` 跨帧复用（管线、中间画布都缓存）；同时只画一帧。并行导出就每段一个 `Compositor`（共用一个 `Gpu`）。

## 颜色（最重要）

| 事项 | 约定 | 为什么 |
|---|---|---|
| 色彩空间 | **BT.709 原色、sRGB 曲线**，SDR | 现版浏览器就是这样显示 SDR 视频和图片 |
| 编码 | **伽马编码的值（非线性）**，不是线性光 | 浏览器的 CSS 混合（mix-blend-mode）、不透明度、滤镜（brightness…）、渐变蒙版都在伽马空间算。要跟现版一样，合成也在伽马空间。已用无头 Chrome 截图对过（见下面“验证”） |
| alpha | **预乘** | 双线性缩放边缘不发黑；混合公式就是按预乘写的 |
| 纹理格式 | 素材/文字/特效输出：`Rgba8Unorm`（或 `Rgba16Float`）；**不要用 `*Srgb` 格式**（会被 GPU 自动转线性，颜色就错了） | 同上 |
| 中间画布 | `Rgba16Float`，同样是伽马值、预乘 | 多层叠加不出色带 |
| 线性光 | 只在**调节内部**临时转（曝光、色温色调、对比度、高光阴影、饱和度），算完转回伽马 | 这些是“光”的操作，现版也是在对数/线性域做的 |
| 视频 | NV12 原样传进来（`Image::from_nv12`），GPU 上按矩阵（709/601/2020）和范围（有限/全）换成 R'G'B'。色度按 MPEG-2 位置（左对齐）插值，跟 ffmpeg 一致 | 有限范围 Y=16→0、235→255，不发灰不死黑 |
| HDR | 不处理。HLG/PQ 素材要 A02 先转成 SDR（BT.709）再给我 | |
| 输出 | `output()` / `read_rgba()`：RGBA8，预乘（画布背景不透明时就是普通 RGB）；`read_nv12()`：**BT.709 有限范围** NV12，色度取 2×2 平均 | 编码器按 BT.709 tv 标记 |

## 尺寸、坐标

- 画布 = 项目分辨率（`Frame.width/height`），NV12 输出要偶数。
- 坐标：画布像素，x 向右、y 向下，角度顺时针为正（跟 core 一样）。
- 图层几何：框（`size`，缩放前像素）的中心放在 `center`；绕 `anchor`（相对框中心）先缩放再旋转；`flip_h/flip_v` 镜像整个框（蒙版、裁剪跟着翻，同 CSS `scale(-1, 1)`）；`crop` 把框四边藏掉（像 CSS `clip-path: inset`，框大小不变）；`fit` 是素材在框里的 object-fit（fill/contain/cover，居中）。边缘按画布像素抗锯齿。
- 缩小显示时自动用 mip（合成器在内容变了之后补 mip，取级时偏 -0.5 级，跟 Chrome 的缩小效果对过）。

## 给 A11（文字）

- 画好的文字位图：CPU 上的就 `Image::from_rgba8(gpu, w, h, data, premultiplied)`（没预乘传 false，这里帮你乘）；GPU 上画的就 `Image::from_texture(tex)`（`Rgba8Unorm` 或 `Rgba16Float`，预乘、伽马值，usage 至少 `TEXTURE_BINDING`；想要缩小时的 mip 就建带多级 mip 的纹理并加 `RENDER_ATTACHMENT`，改了内容调 `mark_changed()`）。
- 位图按**舞台像素**画（字号就是舞台像素），框大小 = 位图大小（`core_adapter::layer` 就是这么算的）。描边、阴影要画进位图里，位图四周留够边。

## 给 A12（特效、转场、动画）—— 已接好

- 合成器里的 `FxRenderer` 按画布格式 `Rgba16Float` 建（`FxRenderer::new(device, Rgba16Float)`），直接读写画布，不经过 RGBA8。
- **特效轨（作用于下面所有层）**：`FrameBuilder::apply(|enc, 到目前为止的画布, 同样大的目标| …)`，在同一个命令编码器里，不另开合成器、不读回。
- **转场**：只挪、缩放、转、改透明度的（推、叠化、穿过去这类）直接用 `transitions::frame` 算好的两层状态，按**整画面**（绕画布中心、位移按画布宽高）叠到两段的图层上；模糊、亮度也由合成器自己画（两遍高斯在画面边上取边缘像素，四边不压暗；render-fx 的螺旋模糊在画面外取透明，铺满的画面四边会发黑）；带裁形、翻转、饱和度、画出来图形的，两段各用 `FrameBuilder::isolated` 画成整张图，调 `FxRenderer::transition`，再 `overlay` 盖回来。
- **片段动画**：`anims::combined` 的状态按**片段自己的框**叠到图层上（CSS translate 的百分比是元素自身大小）。图层有了 `blur`（σ 画布像素，两遍分离高斯）、`clip`（render-fx 的裁形，在框里算，公式照抄 render-fx）、`rotate_y`（透视翻转，视距 1.39 倍框宽），所以这 9 个动画也不用另画。
- **滤镜**：`Grade::cube` / `Cube::then_grade` 把片段 LUT + 滤镜烤成一张 33³ 的表放进图层的 LUT 位（强度 1）；片段有 HSL、曲线、色轮时，先烤它们、再接 .cube 和滤镜，还是一张表（`project.rs` 的 `bake`，见下面“调色台”）；风格（look-*）再在这层画完后用 `apply` 盖它的上层特效（整画面）。

## 人脸打码、防抖（core 的 `Layer.mosaic` / `mosaic_cell` / `steady`）

- 打码：每块（素材画面比例、`oval` 内切椭圆）变成图层的 `Region`，马赛克格子 = `mosaic_cell` × 框宽。画完这层就在画布上打，转场、模糊、整画面特效各条路都带着。
- 防抖：图层的 `content`（画面在框里挪、转、放大，框不动、框外裁掉），公式同 vision 的 `Fix::layer_move`；打码区域跟着画面走。

## 整个草稿：`ProjectRenderer`（给 A13 导出、A14 预览）

```rust
let mut r = ProjectRenderer::new(&gpu, fonts);            // fonts：A11 的 FontLib
r.render_at(&project, t_us, (out_w, out_h), &mut sources)?; // 输出要跟舞台同比例，k = 输出/舞台
r.compositor().read_nv12()? / read_rgba()? / output()       // 给编码器 / 给预览
r.quads_at(&project, t_us, &mut sources)                    // 选中框：每层 (片段 id, 四个角)，舞台像素、左上原点、y 向下，不合成
```

`sources: &mut dyn Sources`：`frame(gpu, &core::Layer) -> Option<Arc<Image>>`（视频按 `source_time` 取帧，图片、贴纸读文件），
`image(gpu, path)`（背景图），`text_file(path)`（.cube）；`matte`、`face_points`（抠像遮罩、美型关键点，草稿 `.yunxin/` 里算好的）拿不到**不算出错**：
这层照原样画，`r.warnings()` 给一句「『片段名』的抠像数据找不到了，这次没抠」，包着别的来源的要把这两个转给里面那个（打码数据在草稿里，不走这条，导出照旧逐帧复查）。`Image` 是 Send + Sync，可以跨线程放。测试用的 `FileSources` 每帧调一次 ffmpeg，很慢，正式的归 A02。
文字、字幕由 A11 的 `TextEngine::draw_layer(layer, stage, k)` 按输出分辨率画，框 = 位图大小，`anchor` 对到位置，`block` 整段动画套上。

## 每层的处理顺序

取素材（NV12→RGB、mip）→ **色度抠图** →（翻转、裁形、框/裁剪/蒙版的覆盖率）→ 锐化 → **美颜** → 去预乘 → **调节**（下表，亮度除外）→ **LUT**（HSL、曲线、色轮 + .cube + 滤镜，最后是旧版滤镜 `legacy_filter`（现版 CSS 颜色滤镜链，`css_filter.rs`，有它时表是 65³）烤成的一张，强度混合，硬件三线性插值）→ 亮度 → **色相 → 黑白 → 反相**（W3C 滤镜矩阵，伽马值）→ 暗角 → 颗粒 → 预乘 → × 框/裁剪/圆角覆盖率 × 蒙版 × 不透明度 → 跟底下混合（W3C 公式）→ 这层的打码区域。
（第四波以前 LUT 在调节前面；现版是先调节（ACEScct 里）、再 HSL 这些、再出屏幕、最后滤镜和 .cube，亮度是 CSS 的 `brightness()` 在最后，现在照这个顺序。同时开着滤镜和曝光、对比这些调节的片段，颜色跟以前略有不同。）
整层的**模糊**（`adjust.blur` 和片段动画的模糊按 σ 平方和合）在这层单独画好后做；**发光**（`adjust.glow`）再把画好的这层取亮部、模糊、相加叠上去。字段和单位见 `界面参数.md`，测试 `tests/adjust_fx.rs`。

| 调节（core 的 -1–1） | 公式 |
|---|---|
| exposure | 线性光 × 2^(2e)（1 = +2 档） |
| temperature / tint | 线性光：红 × 2^(0.4t)，蓝 × 2^(-0.4t)，绿 × 2^(-0.3·tint)（现版常数） |
| contrast | 线性光以中灰 0.18 为轴，对数斜率 × 2^(0.6c)（现版常数） |
| highlights / shadows | 按亮度在中灰上 0–3 档 / 下 0–5 档渐入，最多 ±1 档（**近似**，现版是 OCIO GradingTone，没逐像素对过） |
| saturation | 线性光里离 BT.709 亮度的距离 × (1 + s) |
| brightness | 伽马值 × (1 + b)，就是 CSS `brightness()` |
| sharpen 0–1 | 反锐化：c + k·(c − 四邻平均) |
| vignette 0–1 | 框中心往外，半径 0.3–1 渐暗到 (1 − v) |
| grain 0–1 | 每像素随机 ±0.125·g，种子 `Frame.seed` |

蒙版形状和参数含义照现版 `clip-mask.ts`：线性、镜面、矩形（无圆角）是线性过渡，宽 = 羽化；椭圆照 radial-gradient 的写法；圆角矩形、星、心是高斯模糊过的边（σ = 羽化/3，同现版 SVG 的 feGaussianBlur）。

## 调色台：HSL、曲线、色轮（core 的 `visual.hsl` / `curves` / `wheels`，字段见 `界面参数.md`）

照搬现版的数学，不是近似：`grading.rs` 把画面（屏幕 R'G'B'）按现版 `in-rec709.ctf` 进 ACEScct（2.4 伽马 → ACES 2.0 输出变换的反变换 → AP0→AP1 → ACEScct），
按现版图层里的顺序 **色轮**（OCIO GradingTone，log 风格的暗部/中间调/亮部）→ **曲线**（GradingRGBCurve，单调二次 B 样条，各通道再总的）→ **HSL**（GradingHueCurve，HSY 里色相→色相、色相→饱和度、色相→亮度三条绕圈样条，八个点在现版的 HSL_AT 上），
再按 `out-rec709.ctf` 回屏幕。`aces2.rs` 是现版 `aces2.mjs`（逐行照 OCIO 2.6）搬过来的，`bspline.rs` 是 `bspline.mjs`。界面的数怎么变成这些操作的参数照现版 `adjust.mjs` 的 `withHsl` / `withCurves` / `withWheels`。
- 全是逐像素的颜色函数，烤进片段那张 33³ 表（现版预览也是整条烤 33³、半精度、三线性：`plugins/film/lib/video-lut.mjs`），画的时候只多一次查表。表格点进 ACEScct 那一步只算一次（缓存）。
- 三样都没动（或者动了等于没动：直线曲线、全 0）就不烤，画面一个像素都不变。对比开关（`set_compare`）把它们跟调节、滤镜一起去掉。模糊铺底、封面、导出、预览都走 `ProjectRenderer`，自动带上。
- 跟现版比（`tests/grading.rs`，标准答案是 node 跑现版自己的代码算的：`tests/golden/make_grade_refs.mjs` → `grade_refs.json`）：进出 ACEScct、三种调色，跟现版差 1e-14 以内；
  画出来的像素（`tests/colour_tools.rs`）跟现版预览差 ≤ 1/255，跟不经过表的精确值平均差 1/255 以内，色域边上的纯色（比如 (4, 249, 114)）因为 33³ 表插值最多差 25/255（现版预览一样）。
- 测速（M4 Max，1080×1920 一层视频、每帧重新上传）：只画都不开 ~2660、三样全开 ~2690 帧/秒（就是多查一次表）；画 + 读回 NV12 ~600 / ~570 帧/秒。
  拖滑块时每个新值重烤一张表 ~16 毫秒（release）。`cargo run --release --example grade_sheet -- 视频 出图文件夹` 出几种设置的图、量这些数。

## 片段效果（core 的 `visual.effects`，名字、参数、默认值见 `界面参数.md`）

- `chroma_key` 色度抠图：取素材时就做（每次取样都抠，锐化、磨皮取的邻居也是抠过的）。BT.709 Cb Cr 平面里离抠掉颜色的距离 − 0.8×容差，除以过渡宽 0.01 + 0.3×柔和，再 1.5 次方 = alpha（同 OBS 的色度键）；去溢色把抠掉颜色的主通道（绿幕 G）超出另两个通道里大的那个的部分压掉 `spill`。输出预乘。
- `beauty` 美颜（不用模型）：认皮肤按颜色（色相 8°–62°、色度/亮度 0.04–0.55、亮度 > 0.1），用多取 3 级 mip 的颜色认（不然视频压缩的 8×8 色块在边界上一块算一块不算，会花）；5×5 双边模糊（间距按素材短边 (1.5 + 4×磨皮)/1080）混回 0.8×磨皮；美白 = 滤色 0.25×强度，只提亮受光的（亮度 0.2–0.5 渐入，棕发亮丝不发灰）；清晰加到锐化上。开了美颜，素材 1:1 显示时也补 mip。
- `cutout` 智能抠像、`reshape` 美型：要模型，不画。
- 画布模糊铺底用主轨这一帧的画面 cover 铺满，**带上这个片段的调色（HSL、曲线、色轮、滤镜、LUT 烤成的表，调节），打上它的人脸码、手动框**（框按素材比例，格子按铺底像素），再模糊；不带防抖、抠图、美颜。模糊 σ = amount × 舞台短边 × 5%，amount 不到 0.8 按 0.8（`core_adapter::MIN_FILL_BLUR`，脸在放大的铺底里认不出来）。

## 验证

- `tests/chrome.rs`：同一场景（位置、cover、contain、圆角、不透明度、旋转、multiply/screen/overlay/soft-light、线性/镜面/椭圆蒙版、brightness）在无头 Chrome 里截图（`tests/golden/make_refs.py`）跟我们画的比。
- `tests/video_color.rs`：BT.709 有限范围视频帧，我们的 NV12→RGB 对 ffmpeg 的标准换算。
- `tests/basic.rs`：混合公式逐个对 W3C；LUT 恒等/反相；NV12 输出黑 16、白 235。
- `tests/scene.rs`：星/心/圆角矩形蒙版、LUT、调节、马赛克、模糊打码、模糊背景、镜像锚点裁剪的金图，并检查同一帧画两次完全一样。
- `tests/project.rs`：一个真草稿（圆形展开转场、下雪特效轨、奶油肌滤镜、电影感风格、由虚变实、逐字升起标题、逐字高亮字幕、模糊背景）四个时刻的金图；换一个渲染器再画一遍逐像素相同；2 倍输出缩回来对 1 倍；推的转场两段位置对。
- `tests/edges.rs`：整层模糊、模糊背景、打码模糊/马赛克、8 种带模糊的转场，铺满的纯灰四边一圈都不能变暗。
- `tests/picture.rs`：合成绿幕（明暗不匀带噪点、边上反绿光）抠完背景 alpha ≤ 2/255、主体不变，叠灰底 G 超出 R/B 不过 10/255（不去溢色时 > 25）；美颜拉满皮肤斑点少四成以上、非肤色一个像素不动、发际线不糊，美白只亮皮肤；横屏素材放竖屏模糊铺底（上下是糊开的画面，片段原样盖上，防抖不挪铺底）；铺底最小档 + 手动框：铺底里那块先打码再糊、没有细节，最小档有下限；e2e 口播样片（真视频，裁成横的）铺底照样铺上，脸打码时铺底里的那截脸也打了码（样片不在就跳过）。`YUNXIN_SHOTS=<文件夹>` 出对比图；真人照片看美颜：`cargo run --release --example beauty_sheet -- 照片 出图.png`。
- `tests/grading.rs`、`tests/colour_tools.rs`：HSL、曲线、色轮跟现版的数学、现版预览比（见“调色台”）；红的 HSL 只动红、蓝和灰不动；S 曲线中点不动、对比加大；只动红曲线红变得多；暗部色轮推蓝只动暗的；不改画面的设置跟没写逐像素一样；对比开关绕开；模糊铺底跟着变。`YUNXIN_SHOTS=<文件夹>` 出色块对比图。
- `tests/mosaic_steady.rs`：打码计划每一帧区内每格一个颜色、区外逐像素不变、计划外不打；防抖到最大偏移也不露黑边，挪的方向对。
- 测速：`cargo run --release --example bench`（合成器；M4 Max 上 1080×1920 一层视频每帧上传：不开 ~2800、色度抠图 ~2800、美颜整屏肤色最坏 ~480、抠图 + 美颜 ~310 帧/秒）、`cargo run --release --example bench_project`（整草稿）。
