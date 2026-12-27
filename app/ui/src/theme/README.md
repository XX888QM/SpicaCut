# 深浅色（theme/）

两套主题：**深色**（默认，石墨灰面板和叶绿主色）和**浅色**（以现版浅色那套为底重新调的），加「跟随系统」。

## 文件

| 文件 | 管什么 | 归谁 |
|---|---|---|
| `tokens.css` | 通用的颜色名：底、字、线、绿、红黄绿状态、片段颜色、播放器四周 | I3 |
| `editor.css` | 剪辑页自己的：时间线刻度、标记、分割线、开关、滑轨… | I4（往里加） |
| `brand.css` | 标志叶片、关于页底色、进度条亮端 | I3 |
| `index.ts` | 切换的 API | I3 |

## 规矩（组件都要照着做）

1. **组件里不写颜色。** 不写 `#fff`、`rgb(...)`、`text-white`、`bg-black/60`、`text-red-400`；用下面的名字：
   CSS 里 `var(--text-muted)`，Tailwind 里 `text-muted`、`bg-panel`、`border-line`、`bg-scrim/60`、`text-on-scrim`。
   `npm test` 里 `src/i18n/hardcoded.test.ts` 查这条（也查硬写的中文）；真有理由的写进 `src/i18n/hardcoded-allow.txt`，写原因。
2. **新加一个颜色名，两套都给值**（`[data-theme='dark']` 和 `[data-theme='light']` 两段里各一行），浅色的值要量对比度（见下）。
3. **盖在画面上的**（缩略图上的角标、播放器上的字）用 `--scrim` / `--on-scrim`：底下是画面，两套主题都是黑底白字。
4. **播放器画面四周**用 `--bg-viewer`（两套都是暗的，剪辑软件都这样）；画面上的选中框 `--stage-select`（白）。
5. 画在 canvas 上的（波形、电平）读的是变量的当下值，主题换了要重画：`useTheme().theme` 放进 effect 的依赖。
6. 叶绿分两个：`--primary` 是主按钮的**底**（上面的字用 `--on-primary`）；`--accent` 是写在面板上的**绿字、选中、焦点框**。
   浅色里两个不一样（亮叶绿在白底上看不清），别拿 `--primary` 写字、别拿 `--accent` 当按钮底。

## 颜色名

| 名字 | Tailwind | 用在 |
|---|---|---|
| `--bg-app` | `bg-app` | 窗口底、卡片之间的缝 |
| `--bg-page` | `bg-page` | 整屏的页（首页、设置页）的底：比面板间的缝亮一档 |
| `--bg-panel` | `bg-panel` | 四块面板 |
| `--bg-head` | `bg-head` | 卡片顶上那条 |
| `--bg-well` | `bg-well` | 凹下去的：搜索框、数字框 |
| `--bg-pill` | `bg-pill` | 小胶囊、页签底 |
| `--bg-raised` | `bg-raised` | 卡片、弹窗 |
| `--bg-overlay` / `--overlay-line` | `bg-overlay` | 菜单、浮层和它的边 |
| `--dialog-side` / `--dialog-shade` / `--dialog-shadow` | — | 大弹窗的侧栏、遮罩、阴影 |
| `--dock-line` | — | 面板之间的线 |
| `--bg-field` `--bg-hover` `--bg-pressed` `--bg-selected` | `bg-field` `bg-hover` `bg-pressed` `bg-selected` | 半透明的：输入框、指着、按下、选中 |
| `--nav-hover` `--nav-selected` | — | 侧栏的行 |
| `--scrollbar` | — | 滚动条 |
| `--text` `--text-muted` `--text-faint` | `text-fg` `text-muted` `text-faint` | 字的三档 |
| `--border` `--border-strong` | `border-line` `border-line-strong` | 线 |
| `--primary` `--primary-hover` `--on-primary` | `bg-primary` `text-on-primary` | 主按钮 |
| `--accent` `--accent-soft` | `text-accent` | 选中、绿字、焦点框 |
| `--switch-on` | — | 开关开着 |
| `--ok` `--warn` `--err` | `text-ok` `text-warn` `text-err` | 状态（图标、点、线） |
| `--err-text` | `text-err-text` | 写在面板上的红字（报错原话） |
| `--scrim` `--on-scrim` | `bg-scrim/60` `text-on-scrim` | 盖在画面上的底和字 |
| `--clip-video` `--clip-image` `--clip-text` `--clip-sticker` `--clip-filter` `--clip-effect` `--clip-audio` | — | 时间线片段（白字） |
| `--tl-playhead` `--tl-select` | — | 播放头、选中片段的框（深色白、浅色墨） |
| `--bg-viewer` `--on-viewer` `--stage-select` | `bg-viewer` `text-on-viewer` | 播放器画面四周、上面的字、画面上的选中框 |

剪辑页自己的（`editor.css`，每个名字旁边写着用在哪）：时间线 `--tl-*`（刻度、标记、分割线、选中框里垫的那道、波形、拖动的影子…）、片段上的 `--on-clip*`、开关滑轨 `--ed-switch-*` `--ed-slider-*`、属性面板调色页 `--ed-insp-*` `--ed-hsl-*` `--ed-curve-*` `--ed-wheel-*` `--ed-rgb-*`、曲线变速 `--ed-speed-*`、提示条 `--ed-note-*`、AI 演播 `--ed-live-*` `--ed-strike-*`、花字小图 `--ed-art-*`（两套都是暗底）、播放器整块 `--ed-viewer-*`（浅色主题里也是暗的）、播放器旁的音量表 `--ed-meter-*`（第七波 K2，两套一样）。

字体、圆角、尺寸（不分主题）在 `styles.css`：`--font-ui` `--font-num` `--card-radius` `--card-head` `--gap` `--topbar`。

## API（`import { … } from '../theme'`）

```ts
type ThemeChoice = 'dark' | 'light' | 'system';
type Theme = 'dark' | 'light';
useTheme(): { choice, theme, set }   // 组件里：选的、真用的、换
setTheme(c): Promise<void>            // 马上换，存进设置 settings.ui.theme
themeChoice(), currentTheme()         // 组件外读
initTheme()                           // main.tsx 开头叫一次（以设置里存的为准，听系统深浅变化）
```

显示成 `<html data-theme="dark|light">`。不闪：`index.html` 里一小段脚本在第一帧前按 localStorage `yx.theme`（设置的影子）设好。

## 浅色的对比度（WCAG，正文要 ≥4.5:1）

`node --test src/theme/contrast.test.ts`（`npm test` 里）从 `tokens.css` 和 `editor.css` 读值算，低于线就挂；还查两个文件里每个颜色名深浅两套都给了值（浅色漏写会悄悄用深色的值）。剪辑页新加的字色、底色，把要量的那对加进测试里的 `EDITOR` 表。
