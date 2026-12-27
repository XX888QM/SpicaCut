
#[derive(Debug, Clone)]
pub enum H {
    El(El),
    Text(String),
}

#[derive(Debug, Clone, Default)]
pub struct El {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<H>,
}

impl El {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    pub fn classes(&self) -> Vec<&str> {
        self.attr("class").map(|c| c.split_whitespace().collect()).unwrap_or_default()
    }
    pub fn has_class(&self, c: &str) -> bool {
        self.classes().contains(&c)
    }
    pub fn find_class(&self, c: &str) -> Option<&El> {
        for k in &self.kids {
            if let H::El(e) = k {
                if e.has_class(c) {
                    return Some(e);
                }
                if let Some(f) = e.find_class(c) {
                    return Some(f);
                }
            }
        }
        None
    }
    pub fn styles(&self, out: &mut String) {
        for k in &self.kids {
            if let H::El(e) = k {
                if e.tag == "style" {
                    for t in &e.kids {
                        if let H::Text(s) = t {
                            out.push_str(s);
                            out.push('\n');
                        }
                    }
                } else {
                    e.styles(out);
                }
            }
        }
    }
}

const VOID: &[&str] = &["br", "meta", "img", "input", "link", "hr"];
const RAW: &[&str] = &["style", "script", "title"];

pub fn parse(src: &str) -> El {
    let mut stack: Vec<El> = vec![El { tag: "#root".into(), ..Default::default() }];
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            if src[i..].starts_with("<!--") {
                i = src[i..].find("-->").map(|j| i + j + 3).unwrap_or(b.len());
                continue;
            }
            if src[i..].starts_with("<!") {
                i = src[i..].find('>').map(|j| i + j + 1).unwrap_or(b.len());
                continue;
            }
            if src[i..].starts_with("</") {
                let end = src[i..].find('>').map(|j| i + j).unwrap_or(b.len());
                let tag = src[i + 2..end].trim().to_ascii_lowercase();
                i = end + 1;
                if let Some(pos) = stack.iter().rposition(|e| e.tag == tag) {
                    while stack.len() > pos {
                        let e = stack.pop().unwrap();
                        stack.last_mut().unwrap().kids.push(H::El(e));
                    }
                }
                continue;
            }
            let (el, end, self_close) = open_tag(src, i);
            i = end;
            let tag = el.tag.clone();
            if RAW.contains(&tag.as_str()) {
                let close = format!("</{tag}");
                let stop = src[i..].find(&close).map(|j| i + j).unwrap_or(b.len());
                let mut el = el;
                el.kids.push(H::Text(src[i..stop].to_string()));
                stack.last_mut().unwrap().kids.push(H::El(el));
                i = src[stop..].find('>').map(|j| stop + j + 1).unwrap_or(b.len());
                continue;
            }
            if self_close || VOID.contains(&tag.as_str()) {
                stack.last_mut().unwrap().kids.push(H::El(el));
            } else {
                stack.push(el);
            }
        } else {
            let next = src[i..].find('<').map(|j| i + j).unwrap_or(b.len());
            let t = decode(&src[i..next]);
            if !t.is_empty() {
                stack.last_mut().unwrap().kids.push(H::Text(t));
            }
            i = next;
        }
    }
    while stack.len() > 1 {
        let e = stack.pop().unwrap();
        stack.last_mut().unwrap().kids.push(H::El(e));
    }
    stack.pop().unwrap()
}

fn decode(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", "\u{a0}").replace("&amp;", "&")
}

fn open_tag(src: &str, start: usize) -> (El, usize, bool) {
    let b = src.as_bytes();
    let mut i = start + 1;
    let ts = i;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let mut el = El { tag: src[ts..i].to_ascii_lowercase(), ..Default::default() };
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            return (el, i, false);
        }
        if b[i] == b'>' {
            return (el, i + 1, false);
        }
        if b[i] == b'/' {
            let end = src[i..].find('>').map(|j| i + j + 1).unwrap_or(b.len());
            return (el, end, true);
        }
        let ks = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'>' && b[i] != b'/' {
            i += 1;
        }
        let key = src[ks..i].to_string();
        let mut val = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            let q = b[i];
            if q == b'"' || q == b'\'' {
                let end = src[i + 1..].find(q as char).map(|j| i + 1 + j).unwrap_or(b.len());
                val = decode(&src[i + 1..end]);
                i = end + 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                val = src[vs..i].to_string();
            }
        }
        el.attrs.push((key, val));
    }
}
