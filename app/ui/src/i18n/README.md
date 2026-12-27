# 多语言（i18n/）

中文 / English / 跟随系统，没选过是中文。中文是源头，英文缺哪条就显示中文那条（`npm test` 会点名缺的）。
**只管界面自己的字**：engine 和外壳回来的话（功能的回复、报错原话、导入报告、AI 的回答）照旧是中文，设置页「语言」下面写着这一句。

## 文件

| 文件 | 管什么 | 归谁 |
|---|---|---|
| `zh/<块>.ts`、`en/<块>.ts` | 每块一对：`common` `home` `shell` `settings` `material` `chat` 归 I3；`editor` `talk` 归 I4 | 见左 |
| `index.ts` | `t()`、`useT()`、`useLang()`、表；不碰 api，node 测试能 import | I3 |
| `format.ts` | 数、日期按语言写 | I3 |
| `settings.ts` | 存盘（`settings.ui.lang`）、告诉外壳（`shell_set_lang`）、`initLang()`、`setLang()` | I3 |
| `i18n.test.ts` | 英文不缺、键名、不重名、占位一样 | — |
| `hardcoded.test.ts` + `hardcoded-allow.txt` | 组件里不许硬写中文和颜色；例外一行一条写原因 | — |

## 用法

```tsx
import { useT } from '../i18n';

function DraftCard({ n }: { n: number }) {
  const t = useT();                       // 语言换了这个组件重画
  return <span title={t('home.drafts.count', { n })}>{t('home.drafts.title')}</span>;
}
```

- 组件里一律 `const t = useT()`（不调 hook 的组件语言换了不重画）。组件外（纯函数、`toolCard.ts` 这种）直接 `import { t } from '../i18n'`，由叫它的组件负责重画。
- `t(key, params?)`：键有类型（打错了 tsc 报），`{名字}` 换成 `params` 里的值；没有复数，英文写成不用分单复数的说法（`Drafts: 3`、`3 min`）。
- 要知道现在是哪种语言（排版、拼接顺序不同）：`useLang().lang` → `'zh' | 'en'`；组件外 `currentLang()`。

## 键怎么起名

`<块>.<地方>.<意思>`，全小写驼峰：`home.drafts.empty`、`shell.export.title`、`settings.general.theme`。
块名就是文件名（测试查：`zh/home.ts` 里的键都得以 `home.` 开头，两块之间不能重名）。大家都用的词放 `common.`（`common.cancel`）。
一句话一个键，别拆成碎片拼（英文语序不一样）；要插数就用占位：`'{n} 个草稿'` / `'{n} drafts'`。

## 加一条字

1. `zh/<块>.ts` 里加 `'块.地方.意思': '中文',`
2. `en/<块>.ts` 里加同一个键的英文（类型只认中文里有的键）。
3. 组件里 `t('块.地方.意思')`。`npm test` 过：英文不缺、`{占位}` 中英一样、组件里没剩硬写的中文。

英文要像产品写的，不逐字翻：按钮用动词开头、首字母大写（`Export`、`Add to timeline`），短到放得进同一个位置；
中文里的「」改成英文的 “” 或去掉。长了先缩写词，不改排版。

## 数、时长、日期

| 要写的 | 用 | 中文 | English |
|---|---|---|---|
| 数 | `fmtNum(1234.5)` | 1,234.5 | 1,234.5 |
| 日期 | `fmtDate(ms)` / `'month-day'` / `'time'` / `'full'` | 2025年12月9日 / 12月9日 / 14:20 | Dec 9, 2025 / Dec 9 / 14:20 |
| 时长 | `duration(秒)`（`lib/format.ts`） | 1:02:05 | 1:02:05 |
| 多久以前 | `when(ms)`（`lib/format.ts`） | 刚刚 / 5分钟前 / 今天 14:20 / 昨天 | Just now / 5 min ago / Today 14:20 / Yesterday |
| 还要多久 | `eta(秒)`（`lib/format.ts`） | 1 分 5 秒 | 1 min 5 s |
| 大小 | `bytes(n)`（`lib/format.ts`） | 1.2 GB | 1.2 GB |

都用 `Intl`，地区码跟着现在的语言（`zh-CN` / `en-US`）。

## 外壳那头

显示的语言一变，界面调 `shell_set_lang({ lang: 'zh' | 'en' })`：软件菜单整个重造（快捷键方案挂的键照旧）、窗口标题、系统选文件框的类型名跟着换。
外壳报错的原话、engine 的回复不翻。
