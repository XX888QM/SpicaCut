
pub const LABELS_EN: &[(&str, &str)] = &[
    ("标题", "Title"),
    ("副标题", "Subtitle"),
    ("第一行", "Line 1"),
    ("第二行", "Line 2"),
    ("编号", "Number"),
    ("说明", "Note"),
    ("姓名", "Name"),
    ("身份", "Role"),
    ("店名", "Shop name"),
    ("地址", "Address"),
    ("提示", "Prompt"),
    ("电话", "Phone"),
    ("上面的字", "Top text"),
    ("价格", "Price"),
    ("下面的字", "Bottom text"),
    ("左上", "Top left"),
    ("金额", "Amount"),
    ("单位", "Unit"),
    ("条件", "Terms"),
    ("原价", "Original price"),
    ("现价说明", "Sale label"),
    ("现价", "Sale price"),
    ("文字", "Text"),
    ("第一条", "Point 1"),
    ("第二条", "Point 2"),
    ("第三条", "Point 3"),
    ("金句", "Quote"),
    ("谁说的", "Who said it"),
    ("点之前", "Before tap"),
    ("点之后", "After tap"),
    ("第一下", "First beat"),
    ("第二下", "Second beat"),
    ("第三下", "Third beat"),
    ("大标题", "Headline"),
    ("日期", "Date"),
    ("几点", "Time of day"),
    ("在干嘛", "Doing what"),
    ("大字", "Big text"),
    ("一句话", "One line"),
    ("店里特色", "House specialty"),
    ("红章", "Red stamp"),
    ("菜名", "Dish name"),
    ("评价", "Review"),
    ("营业时间", "Opening hours"),
    ("倒计时的字", "Countdown text"),
    ("优惠", "Offer"),
    ("小标题", "Heading"),
    ("改造前", "Before"),
    ("改造后", "After"),
    ("第一步", "Step 1"),
    ("第二步", "Step 2"),
    ("第三步", "Step 3"),
    ("房子名字", "Property name"),
    ("面积", "Floor area"),
    ("户型", "Layout"),
    ("总价", "Total price"),
    ("哪间屋", "Which room"),
    ("好在哪", "Why it's good"),
    ("联系人", "Contact"),
    ("一句诗", "A line of verse"),
    ("小字", "Small print"),
    ("祝福", "Wishes"),
    ("喊一句", "Shout-out"),
    ("第二句", "Second line"),
    ("卖点", "Selling point"),
    ("价格前面", "Before price"),
    ("价格后面", "After price"),
    ("怎么买", "How to buy"),
    ("数字", "Figure"),
    ("知识点", "Tip"),
    ("第一句", "First line"),
    ("上联", "Upper scroll"),
    ("下联", "Lower scroll"),
    ("横批", "Banner"),
    ("落款", "Signature"),
    ("大数字", "Big figure"),
    ("东西", "Item"),
    ("减多少", "Discount"),
    ("优点", "Strength"),
    ("怎么领", "How to claim"),
    ("客户说的话", "Customer quote"),
    ("谁", "Who"),
    ("名字", "Name text"),
    ("做什么的", "What they do"),
    ("重点", "Key point"),
    ("年货", "Festive goods"),
    ("店名地址", "Shop and address"),
    ("地方", "Place"),
    ("想说的话", "Message"),
    ("邮戳", "Postmark"),
    ("店里卖什么", "What we sell"),
    ("目的地", "Destination"),
    ("多远", "How far"),
    ("第几站", "Stop number"),
    ("岗位一", "Job 1"),
    ("待遇一", "Pay 1"),
    ("岗位二", "Job 2"),
    ("待遇二", "Pay 2"),
    ("岗位三", "Job 3"),
    ("待遇三", "Pay 3"),
    ("上面写", "Upper text"),
    ("下面写", "Lower text"),
    ("中间大字", "Center text"),
    ("项目", "Service"),
    ("时间", "Time"),
    ("款式", "Style"),
    ("刊名", "Magazine name"),
    ("主题", "Theme"),
    ("第几期", "Issue"),
    ("穿什么", "What to wear"),
    ("怎么搭", "How to pair"),
    ("短句", "Short line"),
    ("课程", "Course"),
    ("客户说", "Customer says"),
    ("客户又说", "Customer adds"),
    ("我回", "We reply"),
    ("怎么找", "How to find us"),
    ("车名", "Car name"),
];

pub fn label_en(zh: &str) -> Option<&'static str> {
    LABELS_EN.iter().find(|x| x.0 == zh).map(|x| x.1)
}

pub fn clip_name_en(zh: &str) -> Option<String> {
    if let Some(label) = zh.strip_prefix("文字·") {
        return label_en(label).map(|l| format!("Text · {l}"));
    }
    if let Some(n) = zh.strip_prefix("画面 ") {
        return n.parse::<u32>().ok().map(|n| format!("Shot {n}"));
    }
    Some(match zh {
        "背景" => "Background",
        "转场" => "Transition",
        "氛围" => "Ambience",
        "边框" => "Border",
        _ => return None,
    }.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn 每个能改的字都有英文名() {
        let mut miss: Vec<String> = crate::builtin::text_templates().iter().flat_map(|t| t.fields.iter().map(|f| f.label.clone())).chain(crate::builtin::templates().iter().flat_map(|t| t.fields.iter().map(|f| f.label.clone()))).filter(|l| super::label_en(l).is_none()).collect();
        miss.sort();
        miss.dedup();
        assert!(miss.is_empty(), "这些字段没有英文名，加进 LABELS_EN：{miss:?}");
        let mut en: Vec<&str> = super::LABELS_EN.iter().map(|x| x.1).collect();
        en.sort();
        let n = en.len();
        en.dedup();
        assert_eq!(en.len(), n, "LABELS_EN 里有两个中文名配了同一个英文名");
    }

    #[test]
    fn 模板每一层都有英文名() {
        let mut miss: Vec<String> = crate::builtin::templates().iter().flat_map(|t| t.clips.iter().map(|c| c.name.clone())).filter(|n| super::clip_name_en(n).is_none()).collect();
        miss.sort();
        miss.dedup();
        assert!(miss.is_empty(), "这些层没有英文名，加进 clip_name_en：{miss:?}");
        assert_eq!(super::clip_name_en("画面 12").as_deref(), Some("Shot 12"));
        assert_eq!(super::clip_name_en("文字·大标题").as_deref(), Some("Text · Headline"));
    }
}
