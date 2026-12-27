
use crate::plan::{js_round, PClip, Plan, Rate};
use crate::{file_url, num, xml_escape};
use std::collections::HashMap;

const BASIC_TITLE: &str = ".../Titles.localized/Bumper:Opener.localized/Basic Title.localized/Basic Title.moti";

fn attribute(v: &str) -> String {
    xml_escape(v).replace('\t', "&#9;").replace('\n', "&#10;").replace('\r', "&#13;")
}

fn time(frames: f64, r: Rate) -> String {
    let precision: i128 = if frames.fract() == 0.0 { 1 } else { 1_000_000 };
    let n = js_round(frames * precision as f64) as i128 * if r.ntsc { 1001 } else { 1 };
    let d = r.base as i128 * if r.ntsc { 1000 } else { 1 } * precision;
    format!("{n}/{d}s")
}

fn decibels(gain: f64) -> String {
    format!("{}dB", num(20.0 * gain.max(0.000001).log10()))
}

struct Segment<'a> {
    start: i64,
    end: i64,
    src_in: i64,
    clip: Option<&'a PClip>,
}

struct Linked {
    start: i64,
    src_in: i64,
    speed: f64,
    children: Vec<String>,
}

pub(crate) fn document(plans: &[Plan], name: &str) -> String {
    let mut l = vec![
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(),
        "<!DOCTYPE fcpxml>".into(),
        "<fcpxml version=\"1.10\">".into(),
        "  <resources>".into(),
    ];
    let mut projects = Vec::new();
    for (i, t) in plans.iter().enumerate() {
        let prefix = if plans.len() > 1 { format!("tl{}-", i + 1) } else { String::new() };
        let (resources, project) = project(t, &prefix);
        l.extend(resources);
        projects.extend(project);
    }
    l.extend(["  </resources>".into(), "  <library>".into(), format!("    <event name=\"{}\">", attribute(name))]);
    l.extend(projects);
    l.extend(["    </event>".into(), "  </library>".into(), "</fcpxml>".into(), String::new()]);
    l.join("\n")
}

fn project(t: &Plan, prefix: &str) -> (Vec<String>, Vec<String>) {
    let rate = t.rate;
    let tm = |f: f64| time(f, rate);
    let (w, h) = (t.width, t.height);

    let format = |id: &str, fw: u32, fh: u32, r: Rate| {
        format!("    <format id=\"{id}\" frameDuration=\"{}\" width=\"{fw}\" height=\"{fh}\" colorSpace=\"1-1-1 (Rec. 709)\"/>", time(1.0, r))
    };
    let mut resources = vec![format(&format!("{prefix}sequence-format"), w, h, rate)];
    for f in &t.files {
        if let Some(v) = &f.video {
            resources.push(format(&format!("format-{}", f.id), v.w, v.h, f.native.unwrap_or(rate)));
        }
        let mut asset = format!("    <asset id=\"{}\" name=\"{}\" start=\"0s\" duration=\"{}\"", f.id, attribute(&f.name), tm(f.frames as f64));
        if f.video.is_some() {
            asset += &format!(" hasVideo=\"1\" format=\"format-{}\" videoSources=\"1\"", f.id);
        }
        if let Some((ch, sr)) = f.audio {
            asset += &format!(" hasAudio=\"1\" audioSources=\"1\" audioChannels=\"{ch}\" audioRate=\"{sr}\"");
        }
        resources.extend([format!("{asset}>"), format!("      <media-rep kind=\"original-media\" src=\"{}\"/>", attribute(&file_url(&f.path))), "    </asset>".into()]);
    }

    let main = t.video.first();
    let mut primary: Vec<Segment> = Vec::new();
    let mut cursor = 0;
    for c in main.map_or(&[][..], |m| &m.clips[..]) {
        if c.start > cursor {
            primary.push(Segment { start: cursor, end: c.start, src_in: 0, clip: None });
        }
        primary.push(Segment { start: c.start, end: c.end, src_in: c.src_in, clip: Some(c) });
        cursor = c.end;
    }
    if cursor < t.frames {
        primary.push(Segment { start: cursor, end: t.frames, src_in: 0, clip: None });
    }
    let at = |frame: i64| primary.iter().position(|s| frame >= s.start && frame < s.end).unwrap_or(primary.len().saturating_sub(1));
    let mut seg_children: Vec<Vec<String>> = primary.iter().map(|_| Vec::new()).collect();

    let clip_xml = |c: &PClip, enabled: bool, lane: i64, offset: f64, video: bool, children: Vec<String>, audio: Vec<String>, role: Option<&str>, inherited: f64| -> Vec<String> {
        let tag = if video { "clip" } else { "audio" };
        let speed = c.speed.unwrap_or(1.0) / inherited;
        let duration = (c.end - c.start) as f64 * inherited;
        let pad = if lane == 0 { "            " } else { "              " };
        let mut attrs = vec![
            if video { format!("format=\"{prefix}sequence-format\"") } else { format!("ref=\"{}\"", t.file(c).id) },
            format!("name=\"{}\"", attribute(&c.name)),
            format!("lane=\"{lane}\""),
            format!("offset=\"{}\"", tm(offset)),
            format!("start=\"{}\"", tm(if video { c.src_in as f64 } else { c.src_in as f64 / speed })),
            format!("duration=\"{}\"", tm(duration)),
            format!("enabled=\"{}\"", if enabled && c.enabled { 1 } else { 0 }),
        ];
        if let Some(r) = role {
            attrs.push(format!("role=\"{}\"", attribute(r)));
        }
        let mut l = vec![format!("{pad}<{tag} {}>", attrs.join(" "))];
        let retime = |l: &mut Vec<String>| {
            if (speed - 1.0).abs() <= 1e-6 {
                return;
            }
            let length = t.file(c).frames as f64;
            l.extend([
                format!("{pad}  <timeMap preservesPitch=\"1\">"),
                format!("{pad}    <timept time=\"0s\" value=\"0s\" interp=\"linear\"/>"),
                format!("{pad}    <timept time=\"{}\" value=\"{}\" interp=\"linear\"/>", tm(length / speed), tm(length)),
                format!("{pad}  </timeMap>"),
            ]);
        };
        if video {
            l.push(format!(
                "{pad}  <video ref=\"{}\" name=\"{}\" offset=\"{}\" start=\"{}\" duration=\"{}\">",
                t.file(c).id,
                attribute(&c.name),
                tm(c.src_in as f64),
                tm(c.src_in as f64 / speed),
                tm(duration)
            ));
            retime(&mut l);
            l.push(format!("{pad}  <adjust-conform type=\"none\"/>"));
            if let Some(m) = &c.motion {
                let position = format!("{} {}", num(m.h * w as f64 / h.max(1) as f64 * 100.0), num(-m.v * 100.0));
                let s = num(m.scale / 100.0);
                l.push(format!("{pad}  <adjust-transform position=\"{position}\" scale=\"{s} {s}\"/>"));
            }
            l.extend(audio);
            l.push(format!("{pad}  </video>"));
        } else {
            retime(&mut l);
            if !c.levels.is_empty() {
                l.extend([format!("{pad}  <adjust-volume>"), format!("{pad}    <param name=\"amount\">"), format!("{pad}      <keyframeAnimation>")]);
                for (when, value) in &c.levels {
                    l.push(format!("{pad}        <keyframe time=\"{}\" value=\"{}\"/>", tm(c.src_in as f64 + *when as f64 * c.speed.unwrap_or(1.0)), decibels(*value)));
                }
                l.extend([format!("{pad}      </keyframeAnimation>"), format!("{pad}    </param>"), format!("{pad}  </adjust-volume>")]);
            } else if let Some(g) = c.gain {
                l.push(format!("{pad}  <adjust-volume amount=\"{}\"/>", decibels(g)));
            }
        }
        l.extend(children);
        l.push(format!("{pad}</{tag}>"));
        l
    };

    let mut linked: HashMap<&str, Linked> = HashMap::new();
    for s in &primary {
        if let Some(l) = s.clip.and_then(|c| c.link.as_deref()) {
            linked.insert(l, Linked { start: s.start, src_in: s.src_in, speed: s.clip.and_then(|c| c.speed).unwrap_or(1.0), children: Vec::new() });
        }
    }
    let mut overlays = Vec::new();
    for (i, tr) in t.video.iter().enumerate().skip(1) {
        for c in &tr.clips {
            let parent = at(c.start);
            let offset = (primary[parent].src_in + c.start - primary[parent].start) as f64;
            if let Some(l) = c.link.as_deref() {
                linked.insert(l, Linked { start: c.start, src_in: c.src_in, speed: c.speed.unwrap_or(1.0), children: Vec::new() });
            }
            overlays.push((c, parent, offset, i as i64, tr.enabled));
        }
    }
    for (i, tr) in t.audio.iter().enumerate() {
        for c in &tr.clips {
            let picture = c.link.as_deref().filter(|l| linked.contains_key(l));
            let (p_start, p_in, inherited) = match picture.and_then(|l| linked.get(l)) {
                Some(p) => (p.start, p.src_in, p.speed),
                None => {
                    let s = &primary[at(c.start)];
                    (s.start, s.src_in, 1.0)
                }
            };
            let offset = p_in as f64 + (c.start - p_start) as f64 * inherited;
            let xml = clip_xml(c, tr.enabled, -(i as i64) - 1, offset, false, Vec::new(), Vec::new(), Some(&tr.name), inherited);
            match picture.and_then(|l| linked.get_mut(l)) {
                Some(p) => p.children.extend(xml),
                None => seg_children[at(c.start)].extend(xml),
            }
        }
    }
    for (c, parent, offset, lane, enabled) in overlays {
        let audio = c.link.as_deref().and_then(|l| linked.remove(l)).map(|p| p.children).unwrap_or_default();
        seg_children[parent].extend(clip_xml(c, enabled, lane, offset, true, Vec::new(), audio, None, 1.0));
    }

    let mut effects = Vec::new();
    let font_size = 48.0 * w.min(h) as f64 / h.max(1) as f64;
    for (n, q) in t.cues.iter().enumerate() {
        let (start, end) = (q.start.clamp(0, t.frames), q.end.clamp(0, t.frames));
        if end <= start {
            continue;
        }
        if effects.is_empty() {
            effects.push(format!("    <effect id=\"{prefix}subtitle-title\" name=\"Basic Title\" uid=\"{BASIC_TITLE}\"/>"));
        }
        let parent = at(start);
        let offset = (primary[parent].src_in + start - primary[parent].start) as f64;
        let style = format!("{prefix}subtitle-style-{}", n + 1);
        let attrs = [
            format!("ref=\"{prefix}subtitle-title\""),
            format!("name=\"{}\"", attribute(&q.text)),
            format!("lane=\"{}\"", t.video.len().max(1)),
            format!("offset=\"{}\"", tm(offset)),
            "start=\"0s\"".into(),
            format!("duration=\"{}\"", tm((end - start) as f64)),
            "role=\"titles.字幕\"".into(),
        ];
        seg_children[parent].extend([
            format!("              <title {}>", attrs.join(" ")),
            format!("                <text><text-style ref=\"{style}\">{}</text-style></text>", xml_escape(&q.text)),
            format!("                <text-style-def id=\"{style}\">"),
            format!(
                "                  <text-style font=\"PingFang SC\" fontSize=\"{}\" fontColor=\"1 1 1 1\" strokeColor=\"0 0 0 1\" strokeWidth=\"-2\" shadowColor=\"0 0 0 0.72\" shadowOffset=\"{} 270\" shadowBlurRadius=\"{}\" alignment=\"center\"/>",
                num(font_size),
                num(font_size * 0.05),
                num(font_size * 0.22 * 2.0)
            ),
            "                </text-style-def>".into(),
            "                <adjust-transform position=\"0 -40\"/>".into(),
            "              </title>".into(),
        ]);
    }

    for (n, q) in t.texts.iter().enumerate() {
        let (start, end) = (q.start.clamp(0, t.frames), q.end.clamp(0, t.frames));
        if end <= start {
            continue;
        }
        if effects.is_empty() {
            effects.push(format!("    <effect id=\"{prefix}subtitle-title\" name=\"Basic Title\" uid=\"{BASIC_TITLE}\"/>"));
        }
        let parent = at(start);
        let offset = (primary[parent].src_in + start - primary[parent].start) as f64;
        let style = format!("{prefix}text-style-{}", n + 1);
        let hh = h.max(1) as f64;
        let attrs = [
            format!("ref=\"{prefix}subtitle-title\""),
            format!("name=\"{}\"", attribute(&q.text)),
            format!("lane=\"{}\"", t.video.len().max(1) + 1 + q.lane),
            format!("offset=\"{}\"", tm(offset)),
            "start=\"0s\"".into(),
            format!("duration=\"{}\"", tm((end - start) as f64)),
            format!("enabled=\"{}\"", if q.enabled { 1 } else { 0 }),
            "role=\"titles.文字\"".into(),
        ];
        seg_children[parent].extend([
            format!("              <title {}>", attrs.join(" ")),
            format!("                <text><text-style ref=\"{style}\">{}</text-style></text>", xml_escape(&q.text)),
            format!("                <text-style-def id=\"{style}\">"),
            format!("                  <text-style font=\"PingFang SC\" fontSize=\"{}\" fontColor=\"1 1 1 1\" alignment=\"center\"/>", num(q.size * 1080.0 / hh)),
            "                </text-style-def>".into(),
            format!("                <adjust-transform position=\"{} {}\"/>", num(q.x / hh * 100.0), num(-q.y / hh * 100.0)),
            "              </title>".into(),
        ]);
    }

    let main_enabled = main.is_none_or(|m| m.enabled);
    let mut spine = Vec::new();
    for (i, s) in primary.iter().enumerate() {
        let children = std::mem::take(&mut seg_children[i]);
        match s.clip {
            Some(c) => {
                let audio = c.link.as_deref().and_then(|l| linked.remove(l)).map(|p| p.children).unwrap_or_default();
                spine.extend(clip_xml(c, main_enabled, 0, s.start as f64, true, children, audio, None, 1.0));
            }
            None => {
                spine.push(format!("            <gap name=\"Gap\" offset=\"{}\" start=\"0s\" duration=\"{}\">", tm(s.start as f64), tm((s.end - s.start) as f64)));
                spine.extend(children);
                spine.push("            </gap>".into());
            }
        }
    }

    resources.extend(effects);
    let mut l = vec![
        format!("      <project name=\"{}\">", attribute(&t.name)),
        format!("        <sequence format=\"{prefix}sequence-format\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\" audioLayout=\"stereo\" audioRate=\"48k\">", tm(t.frames as f64)),
        "          <spine>".into(),
    ];
    l.extend(spine);
    l.extend(["          </spine>".into(), "        </sequence>".into(), "      </project>".into()]);
    (resources, l)
}
