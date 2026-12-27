
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    近似,
    丢失,
    说明,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub level: Level,
    pub who: String,
    pub msg: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub items: Vec<Item>,
    pub tracks: usize,
    pub clips: usize,
}

impl Report {
    pub fn add(&mut self, level: Level, who: &str, msg: impl Into<String>) {
        let msg = msg.into();
        if !self.items.iter().any(|i| i.who == who && i.msg == msg) {
            self.items.push(Item { level, who: who.to_string(), msg });
        }
    }
    pub fn count(&self, level: Level) -> usize {
        self.items.iter().filter(|i| i.level == level).count()
    }
    pub fn to_text(&self, draft: &str) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "导入报告：{draft}");
        let _ = writeln!(
            s,
            "导入了 {} 条轨道、{} 个片段；没带过来 {} 项，有变化 {} 项，说明 {} 项。",
            self.tracks,
            self.clips,
            self.count(Level::丢失),
            self.count(Level::近似),
            self.count(Level::说明)
        );
        for (lv, title) in [(Level::丢失, "没带过来的"), (Level::近似, "带过来但有变化的"), (Level::说明, "说明")] {
            let list: Vec<&Item> = self.items.iter().filter(|i| i.level == lv).collect();
            if list.is_empty() {
                continue;
            }
            let _ = writeln!(s, "\n【{title}】");
            for i in list {
                if i.who.is_empty() {
                    let _ = writeln!(s, "- {}", i.msg);
                } else {
                    let _ = writeln!(s, "- {}：{}", i.who, i.msg);
                }
            }
        }
        s
    }
}
