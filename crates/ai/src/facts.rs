
use std::sync::LazyLock;

use regex::Regex;

const CN: [char; 10] = ['零', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const CNUM: &str = "[零〇一二两三四五六七八九十百千万亿]";

fn re(s: &str) -> Regex {
    Regex::new(s).expect("内置正则写错了")
}

pub fn bare(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

pub fn short(s: &str, n: usize) -> String {
    static NL: LazyLock<Regex> = LazyLock::new(|| re(r"\s*\n\s*"));
    NL.replace_all(s.trim(), " ").chars().take(n).collect()
}

pub fn from_cn(s: &str) -> Option<f64> {
    let s = s.replace('两', "二").replace('〇', "零");
    if s.chars().count() >= 2 && s.chars().all(|c| CN.contains(&c)) {
        return s.chars().map(|c| CN.iter().position(|&d| d == c).map(|d| char::from(b'0' + d as u8))).collect::<Option<String>>()?.parse().ok();
    }
    let (mut total, mut group, mut section, mut n) = (0f64, 0f64, 0f64, 0f64);
    for c in s.chars() {
        if let Some(d) = CN.iter().position(|&d| d == c) {
            n = d as f64;
        } else if let Some(u) = match c { '十' => Some(10.0), '百' => Some(100.0), '千' => Some(1000.0), _ => None } {
            section += if n == 0.0 { 1.0 } else { n } * u;
            n = 0.0;
        } else if c == '万' || c == '亿' {
            group += section + n;
            if c == '万' {
                group *= 1e4;
            } else {
                total = (total + group) * 1e8;
                group = 0.0;
            }
            section = 0.0;
            n = 0.0;
        } else {
            return None;
        }
    }
    Some(total + group + section + n)
}

pub fn numbers(text: &str) -> Vec<f64> {
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| re(r"([0-9]+(?:\.[0-9]+)?)\s*([千万亿]?)"));
    static HAN: LazyLock<Regex> = LazyLock::new(|| re(&format!("({CNUM}{{2,}})|({CNUM})[元块折万%％成倍]")));
    let mut out: Vec<f64> = DIGITS
        .captures_iter(text)
        .filter_map(|c| {
            let n: f64 = c[1].parse().ok()?;
            Some(n * match &c[2] { "千" => 1e3, "万" => 1e4, "亿" => 1e8, _ => 1.0 })
        })
        .collect();
    for c in HAN.captures_iter(text) {
        let m = c.get(1).or(c.get(2)).map_or("", |m| m.as_str());
        if let Some(n) = from_cn(m).filter(|n| *n != 0.0) {
            out.push(n);
        }
    }
    out
}

pub fn amounts(text: &str) -> Vec<String> {
    static AMT: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"([0-9]+(?:\.[0-9]+)?|{CNUM}+)\s*(年|天|日|号|周|个?月|小时|分钟|秒|岁|代|折|倍|成)")));
    AMT.captures_iter(text)
        .filter_map(|c| {
            let num = &c[1];
            let n = if num.chars().any(|c| c.is_ascii_digit()) { num.parse().ok()? } else { from_cn(num)? };
            if n == 0.0 || (n == 1.0 && num == "一") {
                return None;
            }
            let unit = match &c[2] { "日" | "号" => "天", "个月" => "月", u => u };
            Some(format!("{n}{unit}"))
        })
        .collect()
}

static CLAIMS: LazyLock<Regex> = LazyLock::new(|| {
    re(&[
        "治", "疗效", "根除", "抗癌", "防癌", "减肥", "瘦身", "美白", "祛", "壮阳", "降[血糖脂压]", "消炎", "杀菌", "抗[衰菌敏氧]", "去皱", "淡斑", "排毒", "免疫", "失眠", "过敏", "[见起奏]效", "有效", "改善", "调理", "养[生颜胃]", "补肾", "三高",
        "天然", "[无零]添加", "有机", "野生", "孕妇", "宝宝", "婴儿", "儿童", "老字号", "老店", "祖传", "百年", "传承", "手工", "现[做摘杀烤]", "进口", "正宗", "原产", "产地", "源头", "厂家", "工厂", "成本价", "批发",
        "销量", "已售", "卖[出了]", "好评", "口碑", "万人", "人气", "爆款", "热销", "热卖", "回头客", "复购", "专利", "认证", "检测", "质检", "权威", "央视", "明星", "网红", "专家", "医生", "官方", "获奖", "金奖", "冠军",
        "包邮", "包退", "包换", "退款", "退货", "免费", "假一赔", "押金", "赠", "送", "半价", "打折", "特价", "立减", "买一", "第二件", "优惠", "限时", "限量", "仅限", "清仓", "秒杀", "涨价", "保修", "质保", "保证", "承诺", "保险",
    ]
    .join("|"))
});

pub fn made_up(text: &str, source: &str) -> Vec<String> {
    let given = numbers(source);
    let dated = amounts(source);
    let mut out: Vec<String> = numbers(text).into_iter().filter(|n| !given.contains(n)).map(|n| n.to_string()).collect();
    out.extend(amounts(text).into_iter().filter(|x| !dated.contains(x)));
    out.extend(CLAIMS.find_iter(text).map(|m| m.as_str()).filter(|w| !source.contains(w)).map(str::to_owned));
    out
}

pub fn invented_facts(text: &str, source: &str) -> Vec<String> {
    static PHONE: LazyLock<Regex> = LazyLock::new(|| re(concat!(
        r"1[3-9][0-9][-\p{Zs}]?[0-9]{4}[-\p{Zs}]?[0-9]{4}|",
        r"(?:0[0-9]{2,3}|\(0[0-9]{2,3}\)|（0[0-9]{2,3}）)[-\p{Zs}]?[0-9]{3,4}[-\p{Zs}]?[0-9]{4}|",
        r"[48]00[-\p{Zs}]?[0-9]{3,4}[-\p{Zs}]?[0-9]{3,4}"
    )));
    static PRICE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"[¥￥]\s*([0-9]+(?:\.[0-9]+)?)|([0-9]+(?:\.[0-9]+)?|{CNUM}+)\s*(?:元|块|折)")));
    static DATE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"([0-9]{{1,4}}|{CNUM}+)\s*(年|月|日|号)|(?:周|星期|礼拜)[一二三四五六日天]|[0-9]{{4}}[-/.][0-9]{{1,2}}[-/.][0-9]{{1,2}}")));
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    static SAID: LazyLock<Regex> = LazyLock::new(|| re(&PHONE.as_str().replace(r"[-\p{Zs}]", r"[\p{Pd}\p{Zs}.·・•‧]")));
    let src_phones: std::collections::HashSet<_> = PHONE.find_iter(source).chain(SAID.find_iter(source)).map(|m| digits(m.as_str())).collect();
    let given = numbers(source);
    let num = |s: &str| if s.chars().any(|c| c.is_ascii_digit()) { s.parse::<f64>().ok() } else { from_cn(s) };
    let mut out = vec![];
    for m in PHONE.find_iter(text) {
        if !src_phones.contains(&digits(m.as_str())) {
            out.push(m.as_str().to_owned());
        }
    }
    for c in PRICE.captures_iter(text) {
        let n = c.get(1).or(c.get(2)).and_then(|m| num(m.as_str()));
        if n.is_some_and(|n| n != 0.0 && !given.contains(&n)) {
            out.push(c[0].to_owned());
        }
    }
    let src_dates: Vec<String> = DATE.captures_iter(source).map(|c| date_key(&c)).collect();
    for c in DATE.captures_iter(text) {
        if !src_dates.contains(&date_key(&c)) {
            out.push(c[0].to_owned());
        }
    }
    out
}

pub fn invented_price(text: &str, source: &str) -> Vec<String> {
    let given = numbers(source);
    let mut out: Vec<String> = numbers(text).into_iter().filter(|n| !given.contains(n)).map(|n| n.to_string()).collect();
    out.dedup();
    out
}

fn date_key(c: &regex::Captures) -> String {
    match (c.get(1), c.get(2)) {
        (Some(n), Some(u)) => {
            let n = if n.as_str().chars().all(|c| c.is_ascii_digit()) { n.as_str().parse().ok() } else { from_cn(n.as_str()) };
            format!("{}{}", n.unwrap_or(-1.0), if u.as_str() == "号" { "日" } else { u.as_str() })
        }
        _ if c[0].starts_with(|ch: char| ch.is_ascii_digit()) => c[0].replace(['/', '.'], "-"),
        _ => c[0].replace(['星', '期', '礼', '拜'], "周").replace("周周", "周").replace('天', "日"),
    }
}

pub fn tidy_words(text: &str) -> (String, Vec<String>) {
    static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        [
            (r"(?:百分之百|百分百|100\s*[%％])", ""),
            (r"(?:全国|全网|全球|世界|行业|业内|同城|本地|销量)(?:排名)?(?:第一|顶级|领先|首选|独家)", ""),
            (r"(?:全国|全网|全球)(最)", "$1"),
            (r"(?:国家级|世界级|全球级|宇宙级|史诗级)", ""),
            (r"(?:顶级|顶尖|极致|极品|至尊|王牌)", "优质"),
            (r"(?:独一无二|绝无仅有|前所未有|史无前例)", "少见"),
            (r"(?:永久|终身|万能|绝对|唯一|首选|全网最|驰名)", ""),
            (r"第一(品牌|名|家|选择|的?\s*$|[，。！,!])", "好$1"),
        ]
        .into_iter()
        .map(|(p, r)| (re(p), r))
        .collect()
    });
    static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"\s{2,}"));
    let mut hits = vec![];
    let mut t = text.to_owned();
    for (rule, to) in RULES.iter() {
        t = rule
            .replace_all(&t, |c: &regex::Captures| {
                let whole = &c[0];
                let kept = c.get(1).map_or("", |m| m.as_str());
                hits.push(whole.strip_suffix(kept).unwrap_or(whole).to_owned());
                let mut out = String::new();
                c.expand(to, &mut out);
                out
            })
            .into_owned();
    }
    let chars: Vec<char> = t.chars().collect();
    let t: String = chars
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if c == '最' && !chars.get(i + 1).is_some_and(|n| "近后多少晚早终初".contains(*n)) {
                hits.push("最".into());
                '更'
            } else {
                c
            }
        })
        .collect();
    (SPACES.replace_all(&t, " ").trim().to_owned(), hits)
}

pub fn parse_json(text: &str) -> Option<serde_json::Value> {
    let a = text.find('{')?;
    let b = text.rfind('}')?;
    if b <= a {
        return None;
    }
    serde_json::from_str(&text[a..=b]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 禁用词() {
        assert_eq!(tidy_words("全网最低价，100%纯棉，最近最多三天").0, "更低价，纯棉，最近最多三天");
        assert_eq!(tidy_words("第一个办法").0, "第一个办法");
        assert_eq!(tidy_words("我们是第一家").0, "我们是好家");
        assert_eq!(tidy_words("顶级服务").1, vec!["顶级"]);
    }

    #[test]
    fn 原话里点号和长横线分隔的电话认得出() {
        for src in ["电话 138.1234.5678", "电话 138–1234–5678", "电话 138—1234—5678", "电话 138·1234·5678", "电话 138－1234－5678", "电话 138•1234•5678"] {
            assert!(invented_facts("电话 13812345678", src).is_empty(), "{src}");
            assert_eq!(invented_facts("电话 13912345678", src), vec!["13912345678"], "{src}");
        }
    }

    #[test]
    fn 编的数字和承诺() {
        assert!(made_up("第一天到店，一个人也行", "").is_empty());
        for t in ["十年老店，值得信赖", "纯天然无添加，孕妇也能吃", "三天见效", "今天下单半价", "24小时发货", "买一送一", "质保三年"] {
            assert!(!made_up(t, "产品名：桂花糕\n价格：39.9元\n卖点：取车10分钟").is_empty(), "{t}");
        }
        assert!(made_up("一天398元，取车十分钟，手工现做，两万公里", "价格：398元/天\n卖点：取车10分钟；手工现做；2万公里").is_empty());
    }

    #[test]
    fn 汉字数字() {
        for (s, n) in [("三百九十八", 398.0), ("十五", 15.0), ("一千零一", 1001.0), ("二零二六", 2026.0), ("一万零五百", 10500.0), ("十二万零三", 120003.0), ("两万", 20000.0)] {
            assert_eq!(from_cn(s), Some(n), "{s}");
        }
        assert_eq!(from_cn("三个"), None);
    }

    #[test]
    fn 价格电话日期() {
        let src = "我们店一天398元，电话 138-0000-1111，12月20日开业";
        assert!(invented_facts("一天398块，打13800001111，12月20号开业", src).is_empty());
        assert_eq!(invented_facts("只要299元", src), vec!["299元"]);
        assert_eq!(invented_facts("电话 13912345678", src), vec!["13912345678"]);
        assert_eq!(invented_facts("周六开业，1月1日截止", src), vec!["周六", "1月", "1日"]);
        assert!(invented_facts("第3段加个字幕", src).is_empty());
    }

    #[test]
    fn 价格字段的光数字() {
        let src = "老板：现价一百九十九，原价 299 元，满300减50";
        for t in ["199", "199元", "一百九十九", "¥199", "原价299", "满300减50"] {
            assert!(invented_price(t, src).is_empty(), "{t}");
        }
        assert_eq!(invented_price("99", src), ["99"]);
        assert_eq!(invented_price("一百五十八元", src), ["158"]);
        assert_eq!(invented_price("199", "现价199元"), Vec::<String>::new());
    }

    #[test]
    fn 找json() {
        assert_eq!(parse_json("好的：\n```json\n{\"cuts\":[]}\n```"), Some(serde_json::json!({"cuts": []})));
        assert_eq!(parse_json("我先帮你剪"), None);
    }
}
