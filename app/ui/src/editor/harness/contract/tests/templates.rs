
use serde_json::{json, Value};
use std::path::PathBuf;
use yunxin_core::*;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn items_ts() -> String {
    let built = yunxin_templates::templates();
    let items: Vec<Value> = yunxin_templates::template_specs()
        .into_iter()
        .map(|spec| {
            let t = built.iter().find(|t| t.id == spec.id);
            let group = t.map_or("一键成片", |t| yunxin_templates::GROUPS.iter().find(|g| g.0 == t.group).map_or(t.group.as_str(), |g| g.1));
            json!({ "id": spec.id, "group": group, "name": spec.name, "kind": "template", "ref": spec.id, "duration": spec.secs.map(|s| (s * 1e6).round() as i64), "template": spec })
        })
        .collect();
    let texts: Vec<Value> = yunxin_templates::text_templates().iter().map(|t| json!({ "id": format!("text:{}", t.id), "group": t.group, "name": t.name, "kind": "text", "ref": format!("text:{}", t.id) })).collect();
    let arts: Vec<Value> = yunxin_render_text::presets::WORD_ART.iter().map(|(id, name, _)| json!({ "id": id, "group": "花字", "name": name, "kind": "text", "ref": id })).collect();
    format!(
        "\
         export const TEMPLATE_ITEMS = {} as const;\n\nexport const TEXT_ITEMS = {} as const;\n\nexport const WORD_ART_ITEMS = {} as const;\n",
        serde_json::to_string(&items).unwrap(),
        serde_json::to_string(&texts).unwrap(),
        serde_json::to_string(&arts).unwrap()
    )
}

#[test]
fn template_items_ts_is_current() {
    let path = dir().join("../template-items.gen.ts");
    let text = items_ts();
    if std::env::var("UPDATE").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(std::fs::read_to_string(&path).unwrap_or_default() == text, "harness/template-items.gen.ts 过期了（模板改了）：UPDATE=1 cargo test --test templates，再跑 recheck.sh");
}

#[test]
fn template_fill_from_the_dialog() {
    let text = std::fs::read_to_string(yunxin_ui_contract::recording_dir().join("templates.json")).expect("先跑 recheck.sh（对话框点出来的 fill → templates.test.ts 写 templates.json）");
    let fx: Value = serde_json::from_str(&text).unwrap();
    if let Err(e) = yunxin_ui_contract::ui_fresh(&fx) {
        panic!("templates.json：{e}：cd app/ui/src/editor/harness && ./recheck.sh");
    }
    let mut p = Project::from_json(&fx["project"].to_string()).unwrap_or_else(|e| panic!("草稿 core 读不进：{e}"));
    let recs = fx["records"].as_array().unwrap();
    assert!(recs.iter().filter(|r| !r["fill"].is_null()).count() >= 3, "对话框录到的模板太少");
    assert!(recs.iter().any(|r| r["template"].as_str().is_some_and(|t| t.starts_with("text:"))), "没有文字模板");
    let mut bad = Vec::new();
    for r in recs {
        let id = r["template"].as_str().unwrap();
        let ops: Vec<Op> = serde_json::from_value(r["ops"].clone()).unwrap_or_else(|e| panic!("{id}：core 读不懂：{e}"));
        p = match apply(&p, &ops) {
            Ok(a) => a.project,
            Err(e) => {
                bad.push(format!("{id}：真 core 不收：{}", e.message));
                continue;
            }
        };
        let clip = p.tracks.iter().flat_map(|t| &t.clips).find(|c| matches!(&c.source, Source::Template { template, .. } if template == id)).unwrap_or_else(|| panic!("{id}：模板片段没放上"));
        let Source::Template { template, params, .. } = &clip.source else { unreachable!() };
        match yunxin_templates::source::resolve(template, params) {
            Err(e) => bad.push(format!("{id}：模板套不上：{e}")),
            Ok((_, inst)) if r["fill"].is_null() => {
                if inst.clips.is_empty() {
                    bad.push(format!("{id}：套出来是空的"));
                } else {
                    println!("好 {id}：文字模板放上了（{} 层）", inst.clips.len());
                }
            }
            Ok((_, inst)) => {
                let all = serde_json::to_string(&inst.clips).unwrap();
                let texts = r["fill"]["texts"].as_object().cloned().unwrap_or_default();
                for (k, v) in &texts {
                    if !all.contains(v.as_str().unwrap()) {
                        bad.push(format!("{id}：改的字 {k}「{v}」没进模板"));
                    }
                }
                let picks: Vec<&str> = r["picks"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("")).collect()).unwrap_or_default();
                if picks.iter().all(|p| p.is_empty()) {
                    bad.push(format!("{id}：对话框里一段素材都没选（样机没点到）"));
                }
                for (i, want) in picks.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
                    let got = inst.slot_media.get(i).and_then(|m| m.as_ref()).map(|m| m.path.as_str());
                    if got != Some(*want) {
                        bad.push(format!("{id}：第 {} 段在对话框里选的是 {want}，模板里放的是 {}", i + 1, got.unwrap_or("（空）")));
                    }
                }
                if let Some(t) = r["fill"]["theme"].as_u64() {
                    if params["fill"]["theme"].as_u64() != Some(t) {
                        bad.push(format!("{id}：选的第 {t} 套配色没写进去"));
                    }
                }
                println!("好 {id}：{} 个空位、{} 处改字都进去了，配色 {}", inst.slot_media.len(), texts.len(), r["fill"]["theme"]);
            }
        }
    }
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn word_art_from_the_text_page() {
    use yunxin_render::{FileSources, Gpu, ProjectRenderer};
    let fx: Value = serde_json::from_str(&std::fs::read_to_string(yunxin_ui_contract::recording_dir().join("templates.json")).expect("先跑 recheck.sh")).unwrap();
    if let Err(e) = yunxin_ui_contract::ui_fresh(&fx) {
        panic!("templates.json：{e}：cd app/ui/src/editor/harness && ./recheck.sh");
    }
    let arts = fx["word_art"].as_array().expect("templates.json 里没有 word_art（templates.test.ts 没录花字）");
    assert_eq!(arts.len(), yunxin_render_text::presets::WORD_ART.len(), "文本页的花字没全录");
    let base = Project::from_json(&fx["project"].to_string()).unwrap();
    let gpu = Gpu::new().expect("这台电脑开不了 GPU");
    let mut fonts = yunxin_render_text::FontLib::new();
    fonts.load_system();
    let mut r = ProjectRenderer::new(&gpu, fonts);
    let d = std::env::temp_dir().join("yunxin-ui-wordart");
    std::fs::create_dir_all(&d).unwrap();
    let mut src = FileSources::new(&d);
    let mut bad = Vec::new();
    for a in arts {
        let id = a["ref"].as_str().unwrap();
        let ops: Vec<Op> = serde_json::from_value(a["ops"].clone()).unwrap();
        let p = match apply(&base, &ops) {
            Ok(x) => x.project,
            Err(e) => {
                bad.push(format!("{id}：真 core 不收：{}", e.message));
                continue;
            }
        };
        let c = p.tracks.iter().flat_map(|t| &t.clips).find(|c| matches!(&c.source, Source::Text(t) if t.word_art.as_deref() == Some(id)));
        let Some(c) = c else {
            bad.push(format!("{id}：放上去读回来不是这个花字"));
            continue;
        };
        let mut plain = p.clone();
        for x in plain.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
            if let Source::Text(t) = &mut x.source {
                t.word_art = None;
            }
        }
        let t = c.start + 1_000_000;
        let mut grab = |q: &Project| {
            r.render_at(q, t, (270, 480), &mut src).unwrap();
            r.compositor().read_rgba().unwrap()
        };
        let (with, without) = (grab(&p), grab(&plain));
        let lit = without.chunks(4).filter(|px| px[..3].iter().any(|v| *v > 100)).count();
        let moved = with.chunks(4).zip(without.chunks(4)).filter(|(x, y)| x.iter().zip(y.iter()).any(|(m, n)| m.abs_diff(*n) > 24)).count();
        if lit < 200 || moved < 200 {
            bad.push(format!("{id}：字的亮点 {lit}，加了花字变了的点 {moved}（花字没画出来）"));
        } else {
            println!("好 {id}：放上了，变了 {moved} 个点");
        }
    }
    assert!(bad.is_empty(), "{} 处不对：\n{}", bad.len(), bad.join("\n"));
}

fn props_ts() -> String {
    let field = |f: &yunxin_templates::Field| json!({ "id": f.id, "label": f.label, "label_en": yunxin_templates::en::label_en(&f.label), "default": f.default, "max": f.max_len });
    let colour = |v: &String| v.starts_with('#');
    let mut rows = Vec::new();
    for t in yunxin_templates::text_templates() {
        let edit: Vec<&String> = t.var_labels.keys().filter(|k| t.vars.get(*k).is_some_and(colour)).collect();
        rows.push((format!("text:{}", t.id), json!({ "fields": t.fields.iter().map(field).collect::<Vec<_>>(), "vars": t.vars, "edit": edit, "slots": [] })));
    }
    for t in yunxin_templates::templates() {
        let vars = t.themes.first().map(|x| x.vars.clone()).unwrap_or_default();
        let edit: Vec<&String> = vars.iter().filter(|(_, v)| colour(v)).map(|(k, _)| k).collect();
        let slots: Vec<Value> = t.slots.iter().enumerate().map(|(i, s)| json!({ "secs": (s.beats * t.music.beat * 1000.0).round() / 1000.0, "video": t.talk && i == 0 })).collect();
        let secs = |beats: f64| (beats * t.music.beat * 10.0).round() / 10.0;
        let layers: Vec<Value> = t.clips.iter().map(|c| json!({ "name": c.name, "name_en": yunxin_templates::en::clip_name_en(&c.name), "from": secs(c.start), "to": secs(c.start + c.beats) })).collect();
        rows.push((t.id.clone(), json!({ "fields": t.fields.iter().map(field).collect::<Vec<_>>(), "vars": vars, "themes": t.themes.iter().map(|x| &x.vars).collect::<Vec<_>>(), "edit": edit, "slots": slots, "layers": layers })));
    }
    let body: Vec<String> = rows.iter().map(|(id, v)| format!("  {}: {},", serde_json::to_string(id).unwrap(), serde_json::to_string(v).unwrap())).collect();
    format!(
        "\
         export interface TplField {{ id: string; label: string; label_en: string | null; default: string; max: number }}\n\
         export interface Tpl {{ fields: TplField[]; vars: Record<string, string>; themes?: Record<string, string>[]; edit: string[]; slots: {{ secs: number; video: boolean }}[]; layers?: TplLayer[] }}\n\
         export interface TplLayer {{ name: string; name_en: string | null; from: number; to: number }}\n\
         export const TEMPLATES: Record<string, Tpl> = {{\n{}\n}};\n",
        body.join("\n")
    )
}

#[test]
fn template_items_for_the_inspector_are_current() {
    let path = dir().join("../../props/templates.gen.ts");
    let text = props_ts();
    if std::env::var("UPDATE").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &text).unwrap();
    }
    assert!(std::fs::read_to_string(&path).unwrap_or_default() == text, "props/templates.gen.ts 过期了（模板改了）：UPDATE=1 cargo test --test templates template_items，再跑 recheck.sh");
}
