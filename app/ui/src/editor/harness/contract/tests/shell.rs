
use std::collections::BTreeMap;
use std::path::PathBuf;
use syn::{FnArg, GenericArgument, Item, Pat, PathArguments, Type};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../../src-tauri/src")
}

fn ty(t: &Type) -> String {
    match t {
        Type::Path(p) => {
            let seg = p.path.segments.last().unwrap();
            let args = match &seg.arguments {
                PathArguments::AngleBracketed(a) => a.args.iter().filter_map(|g| if let GenericArgument::Type(t) = g { Some(ty(t)) } else { None }).collect::<Vec<_>>(),
                _ => vec![],
            };
            if args.is_empty() { seg.ident.to_string() } else { format!("{}<{}>", seg.ident, args.join(", ")) }
        }
        Type::Reference(r) => ty(&r.elem),
        Type::Tuple(t) if t.elems.is_empty() => "()".into(),
        _ => "?".into(),
    }
}

fn ts(rust: &str) -> String {
    let inner = |s: &str, pre: &str| s.strip_prefix(pre).and_then(|x| x.strip_suffix('>')).map(String::from);
    if let Some(x) = inner(rust, "Option<") {
        return ts(&x);
    }
    if let Some(x) = inner(rust, "Vec<") {
        return format!("{}[]", ts(&x));
    }
    match rust {
        "String" | "str" | "PathBuf" => "string".into(),
        "bool" => "boolean".into(),
        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "usize" | "isize" | "f32" | "f64" => "number".into(),
        _ => "unknown".into(),
    }
}

fn ts_struct(rust: &str) -> String {
    let inner = |s: &str, pre: &str| s.strip_prefix(pre).and_then(|x| x.strip_suffix('>')).map(String::from);
    if let Some(x) = inner(rust, "Option<") {
        return ts_struct(&x);
    }
    if let Some(x) = inner(rust, "Vec<") {
        return format!("{}[]", ts_struct(&x));
    }
    rust.to_string()
}

fn injected(rust: &str) -> bool {
    let head = rust.split('<').next().unwrap_or("");
    ["S", "State", "Window", "WebviewWindow", "Webview", "AppHandle", "Channel"].contains(&head)
}

fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn commands() -> BTreeMap<String, Vec<(String, String, bool)>> {
    let lib = std::fs::read_to_string(root().join("lib.rs")).unwrap();
    let file = syn::parse_file(&lib).expect("外壳 lib.rs 读不懂");
    let mut registered = Vec::new();
    fn find(ts: proc_macro2::TokenStream, out: &mut Vec<String>) {
        let toks: Vec<proc_macro2::TokenTree> = ts.into_iter().collect();
        for (i, t) in toks.iter().enumerate() {
            match t {
                proc_macro2::TokenTree::Group(g) => find(g.stream(), out),
                proc_macro2::TokenTree::Ident(id) if id == "commands" => {
                    if let (Some(proc_macro2::TokenTree::Punct(a)), Some(proc_macro2::TokenTree::Punct(b)), Some(proc_macro2::TokenTree::Ident(n))) = (toks.get(i + 1), toks.get(i + 2), toks.get(i + 3)) {
                        if a.as_char() == ':' && b.as_char() == ':' {
                            out.push(n.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    struct V<'a>(&'a mut Vec<String>);
    impl<'ast> syn::visit::Visit<'ast> for V<'_> {
        fn visit_macro(&mut self, m: &'ast syn::Macro) {
            if m.path.segments.last().is_some_and(|s| s.ident == "generate_handler") {
                find(m.tokens.clone(), self.0);
            }
        }
    }
    syn::visit::Visit::visit_file(&mut V(&mut registered), &file);
    assert!(registered.len() > 30, "lib.rs 里没找到 generate_handler!（找到 {}）", registered.len());

    let src = std::fs::read_to_string(root().join("commands.rs")).unwrap();
    let file = syn::parse_file(&src).expect("外壳 commands.rs 读不懂");
    let mut out = BTreeMap::new();
    for item in &file.items {
        let Item::Fn(f) = item else { continue };
        let Some(attr) = f.attrs.iter().find(|a| a.path().segments.last().is_some_and(|s| s.ident == "command")) else { continue };
        let name = f.sig.ident.to_string();
        if !registered.contains(&name) {
            continue;
        }
        let snake = attr.meta.require_list().is_ok_and(|l| l.tokens.to_string().replace(' ', "").contains("rename_all=\"snake_case\""));
        let mut args = Vec::new();
        for a in &f.sig.inputs {
            let FnArg::Typed(pt) = a else { continue };
            let Pat::Ident(id) = &*pt.pat else { panic!("{name} 的参数不是简单的名字") };
            let rust = ty(&pt.ty);
            if injected(&rust) {
                continue;
            }
            let n = id.ident.to_string();
            args.push((if snake { n.clone() } else { camel(&n) }, rust.clone(), rust.starts_with("Option<")));
        }
        out.insert(name, args);
    }
    let missing: Vec<&String> = registered.iter().filter(|r| !out.contains_key(*r)).collect();
    assert!(missing.is_empty(), "generate_handler! 里登记了、commands.rs 里没找到：{missing:?}");
    out
}

struct Shape {
    fields: Vec<(String, String, bool)>,
    strict: bool,
}

fn serde_args(attrs: &[syn::Attribute]) -> String {
    attrs.iter().filter(|a| a.path().is_ident("serde")).filter_map(|a| a.meta.require_list().ok().map(|l| l.tokens.to_string().replace(' ', ""))).collect::<Vec<_>>().join(",")
}

fn structs() -> BTreeMap<String, Shape> {
    let mut out = BTreeMap::new();
    for f in std::fs::read_dir(root()).unwrap().flatten() {
        let p = f.path();
        if p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let file = syn::parse_file(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{} 读不懂：{e}", p.display()));
        for item in &file.items {
            let Item::Struct(st) = item else { continue };
            let derives = st.attrs.iter().filter(|a| a.path().is_ident("derive")).any(|a| a.meta.require_list().is_ok_and(|l| l.tokens.to_string().contains("Deserialize")));
            if !derives {
                continue;
            }
            let outer = serde_args(&st.attrs);
            let camel_all = outer.contains("rename_all=\"camelCase\"");
            let default_all = outer.split(',').any(|x| x == "default");
            let mut fields = Vec::new();
            for fd in &st.fields {
                let Some(ident) = &fd.ident else { continue };
                let inner = serde_args(&fd.attrs);
                if inner.split(',').any(|x| x == "skip" || x == "skip_deserializing") {
                    continue;
                }
                let name = inner.split(',').find_map(|x| x.strip_prefix("rename=\"").and_then(|r| r.strip_suffix('"')).map(String::from)).unwrap_or_else(|| if camel_all { camel(&ident.to_string()) } else { ident.to_string() });
                let rust = ty(&fd.ty);
                let optional = rust.starts_with("Option<") || default_all || inner.split(',').any(|x| x == "default" || x.starts_with("default="));
                fields.push((name, rust, optional));
            }
            out.insert(st.ident.to_string(), Shape { fields, strict: outer.contains("deny_unknown_fields") });
        }
    }
    out
}

fn enums() -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for f in std::fs::read_dir(root()).unwrap().flatten() {
        let p = f.path();
        if p.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let file = syn::parse_file(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{} 读不懂：{e}", p.display()));
        for item in &file.items {
            let Item::Enum(en) = item else { continue };
            if !en.attrs.iter().filter(|a| a.path().is_ident("derive")).any(|a| a.meta.require_list().is_ok_and(|l| l.tokens.to_string().contains("Deserialize"))) {
                continue;
            }
            let outer = serde_args(&en.attrs);
            let rule = outer.split(',').find_map(|x| x.strip_prefix("rename_all=\"").and_then(|r| r.strip_suffix('"')).map(String::from));
            let mut vals = Vec::new();
            for v in &en.variants {
                assert!(matches!(v.fields, syn::Fields::Unit), "{}::{} 带数据：界面的选项枚举只放不带数据的分支", en.ident, v.ident);
                let id = v.ident.to_string();
                let own = serde_args(&v.attrs).split(',').find_map(|x| x.strip_prefix("rename=\"").and_then(|r| r.strip_suffix('"')).map(String::from));
                vals.push(own.unwrap_or_else(|| match rule.as_deref() {
                    None => id.clone(),
                    Some("lowercase") => id.to_lowercase(),
                    Some("snake_case") => id.chars().enumerate().flat_map(|(i, c)| if c.is_uppercase() && i > 0 { vec!['_', c.to_ascii_lowercase()] } else { vec![c.to_ascii_lowercase()] }).collect(),
                    Some(r) => panic!("{} 的 rename_all = {r:?} 这里还不认（shell.rs 的 enums() 加一下）", en.ident),
                }));
            }
            out.insert(en.ident.to_string(), vals);
        }
    }
    out
}

fn ts_enum(rust: &str, en: &BTreeMap<String, Vec<String>>) -> Option<String> {
    let inner = |s: &str, pre: &str| s.strip_prefix(pre).and_then(|x| x.strip_suffix('>')).map(String::from);
    if let Some(x) = inner(rust, "Option<") {
        return ts_enum(&x, en);
    }
    if let Some(x) = inner(rust, "Vec<") {
        return ts_enum(&x, en).map(|t| format!("({t})[]"));
    }
    en.get(rust).map(|v| v.iter().map(|x| format!("'{x}'")).collect::<Vec<_>>().join(" | "))
}

fn arg_structs() -> BTreeMap<String, Shape> {
    let mut all = structs();
    let mut pending: Vec<String> = commands().values().flatten().map(|a| bare(&a.1)).collect();
    let mut used = BTreeMap::new();
    while let Some(name) = pending.pop() {
        if let Some(shape) = all.remove(&name) {
            pending.extend(shape.fields.iter().map(|field| bare(&field.1)));
            used.insert(name, shape);
        }
    }
    used
}

fn bare(rust: &str) -> String {
    let mut s = rust;
    while let Some(x) = s.strip_prefix("Option<").or_else(|| s.strip_prefix("Vec<")).and_then(|x| x.strip_suffix('>')) {
        s = x;
    }
    s.to_string()
}

fn ts_file() -> String {
    let c = commands();
    let st = arg_structs();
    let en = enums();
    let ts = |r: &str| if st.contains_key(&bare(r)) { ts_struct(r) } else { ts_enum(r, &en).unwrap_or_else(|| ts(r)) };
    let mut s = String::new();
    s.push_str("export const SHELL: Record<string, Record<string, { ts: string; rust: string; optional: boolean }>> = {\n");
    for (n, args) in &c {
        let a: Vec<String> = args.iter().map(|(k, r, o)| format!("{k}: {{ ts: {:?}, rust: {:?}, optional: {o} }}", ts(r), r)).collect();
        s.push_str(&format!("  {n}: {{ {} }},\n", a.join(", ")));
    }
    s.push_str("};\n\n");
    s.push_str("export const STRUCTS: Record<string, Record<string, { ts: string; rust: string; optional: boolean }>> = {\n");
    for (n, sh) in &st {
        let a: Vec<String> = sh.fields.iter().map(|(k, r, o)| format!("{k}: {{ ts: {:?}, rust: {:?}, optional: {o} }}", ts(r), r)).collect();
        s.push_str(&format!("  {n}: {{ {} }},\n", a.join(", ")));
    }
    s.push_str("};\n\n");
    s.push_str("export const ENUMS: Record<string, readonly string[]> = {\n");
    for (n, v) in &en {
        s.push_str(&format!("  {n}: [{}],\n", v.iter().map(|x| format!("'{x}'")).collect::<Vec<_>>().join(", ")));
    }
    s.push_str("};\n\n");
    for (n, v) in &en {
        s.push_str(&format!("export type {n} = {};\n", v.iter().map(|x| format!("'{x}'")).collect::<Vec<_>>().join(" | ")));
    }
    for (n, sh) in &st {
        let a: Vec<String> = sh.fields.iter().map(|(k, r, o)| format!("{k}{}: {}", if *o { "?" } else { "" }, if *o { format!("{} | null", ts(r)) } else { ts(r) })).collect();
        s.push_str(&format!("export interface {n} {{ {} }}\n", a.join("; ")));
    }
    s.push_str("\nexport interface ShellArgs {\n");
    for (n, args) in &c {
        let a: Vec<String> = args.iter().map(|(k, r, o)| format!("{k}{}: {}", if *o { "?" } else { "" }, if *o { format!("{} | null", ts(r)) } else { ts(r) })).collect();
        s.push_str(&format!("  {n}: {{ {} }};\n", a.join("; ")));
    }
    s.push_str("}\n");
    s
}

#[test]
fn shell_gen_ts_is_current() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../shell.gen.ts");
    let text = ts_file();
    if std::env::var("UPDATE").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(std::fs::read_to_string(&path).unwrap_or_default() == text, "harness/shell.gen.ts 过期了（外壳命令改了）：UPDATE=1 cargo test --test shell，再跑 recheck.sh");
    let c = commands();
    let keys = |n: &str| c[n].iter().map(|a| a.0.clone()).collect::<Vec<_>>();
    assert_eq!(keys("layers_at"), ["id", "t_us"]);
    assert_eq!(keys("preview_loop"), ["id", "on", "from_us", "to_us"]);
    assert_eq!(keys("media_waveform"), ["path", "pxPerSec"]);
}

#[test]
fn shell_arg_structs_refuse_unknown_fields() {
    let st = arg_structs();
    assert!(st.contains_key("ExportOptions") && st.contains_key("Rect") && st.contains_key("GifMore"), "没找到导出参数或播放器区域：{:?}", st.keys().collect::<Vec<_>>());
    let lax: Vec<&String> = st.iter().filter(|(_, s)| !s.strict).map(|(k, _)| k).collect();
    assert!(lax.is_empty(), "这些外壳结构体是界面传进来的，要加 #[serde(deny_unknown_fields)]：{lax:?}");
    let f: Vec<&str> = st["ExportOptions"].fields.iter().map(|x| x.0.as_str()).collect();
    assert!(f.contains(&"quality") && f.contains(&"fps"), "ExportOptions 的字段读错了：{f:?}");
}

#[test]
fn shell_arg_struct_options_are_enums() {
    const FREE: &[&str] = &[
        "ExportOptions.output", "ExportOptions.timeline", "ExportOptions.frame", "ExportOptions.templateClip", "GifMore.frame",
        "BatchSpec.name", "BatchSpec.paths", "BatchSpec.shop", "BatchSpec.contact", "BatchSpec.music",
        "BatchSpec.script", "BatchSpec.voiceId", "BatchSpec.logo", "BatchSpec.intro", "BatchSpec.outro",
        "CopyAsk.subject", "CopyAsk.points", "CopyAsk.brand", "CopyAsk.avoid",
        "BatchSpec.font", "BatchSpec.color", "BatchSpec.subtitleStyle", "Cut.title", "Line.text",
    ];
    let en = enums();
    assert_eq!(en.get("BatchTemplate").map(|v| v.join(",")), Some("car,shop,product".into()));
    assert_eq!(en.get("Quality").map(|v| v.join(",")), Some("normal,high,master".into()), "码率档：{en:?}");
    assert_eq!(en.get("VideoCodec").map(|v| v.join(",")), Some("h264,hevc,prores422hq".into()), "第七波 K3 加了 ProRes 422 HQ");
    assert_eq!(en.get("AiProvider").map(|v| v.join(",")), Some("custom".into()));
    let st = arg_structs();
    let strings: Vec<String> = st.iter().flat_map(|(n, s)| s.fields.iter().filter(|f| bare(&f.1) == "String").map(move |f| format!("{n}.{}", f.0))).filter(|f| !FREE.contains(&f.as_str())).collect();
    assert!(strings.is_empty(), "这些字段是字符串：是选项的话改成枚举（serde 认不出报错），真是随便写的字就加进 FREE：{strings:?}");
    let ex = &st["ExportOptions"].fields;
    assert!(ex.iter().any(|f| f.0 == "quality" && bare(&f.1) == "Quality") && ex.iter().any(|f| f.0 == "codec" && bare(&f.1) == "VideoCodec"), "{:?}", ex);
    assert!(st["GifMore"].fields.iter().any(|f| f.0 == "fill" && bare(&f.1) == "Fill"));
}
