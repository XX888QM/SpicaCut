
use crate::plan::{PClip, PTrack, Plan, Rate};
use serde_json::{json, Value};

fn time(value: i64, r: Rate) -> Value {
    json!({ "OTIO_SCHEMA": "RationalTime.1", "value": value, "rate": r.fps() })
}

fn range(start: i64, duration: i64, r: Rate) -> Value {
    json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": time(start, r), "duration": time(duration, r) })
}

fn marker_color(c: Option<yunxin_core::Color>) -> &'static str {
    const NAMES: [(&str, [i32; 3]); 6] =
        [("BLUE", [0, 0, 255]), ("GREEN", [0, 255, 0]), ("YELLOW", [255, 255, 0]), ("ORANGE", [255, 128, 0]), ("RED", [255, 0, 0]), ("PURPLE", [128, 0, 255])];
    let Some(c) = c else { return "BLUE" };
    let d = |rgb: [i32; 3]| (0..3).map(|i| (rgb[i] - c.0[i] as i32).pow(2)).sum::<i32>();
    NAMES.iter().min_by_key(|(_, rgb)| d(*rgb)).map_or("BLUE", |(n, _)| n)
}

pub(crate) fn document(t: &Plan) -> Value {
    let rate = t.rate;
    let markers: Vec<Value> = t
        .markers
        .iter()
        .map(|m| {
            json!({
                "OTIO_SCHEMA": "Marker.1", "name": m.name, "comment": m.name, "color": marker_color(m.color),
                "metadata": { "yunxin": { "id": m.id } }, "marked_range": range(m.frame, 0, rate), "style": "Marker",
            })
        })
        .collect();

    let track_of = |c: &PClip| t.video.iter().chain(&t.audio).find(|tr| tr.clips.iter().any(|x| x.id == c.id));
    let clip = |c: &PClip| -> Value {
        let file = t.file(c);
        let native = file.native.unwrap_or(rate);
        let warped = c.speed.is_some_and(|s| (s - 1.0).abs() > 1e-6);
        let from = rate.convert(c.src_in, native);
        let length = if warped { rate.convert(c.end - c.start, native) } else { rate.convert(c.src_out, native) - from };
        let mut meta = serde_json::Map::new();
        if let Some(m) = &c.motion {
            meta.insert("motion".into(), json!({ "scale": m.scale, "center": { "h": m.h, "v": m.v } }));
        }
        if let Some(g) = c.gain {
            meta.insert("gain".into(), json!(g));
        }
        if !c.levels.is_empty() {
            meta.insert("levels".into(), json!(c.levels.iter().map(|(w, v)| json!({ "when": w, "value": v })).collect::<Vec<_>>()));
        }
        if let Some(l) = &c.link {
            meta.insert("link_group".into(), json!(l));
        }
        if let Some(tr) = track_of(c) {
            meta.insert("track".into(), json!(tr.name));
        }
        meta.insert("enabled".into(), json!(c.enabled));
        if let Some(s) = c.speed {
            meta.insert("speed".into(), json!(s));
        }
        json!({
            "OTIO_SCHEMA": "Clip.2",
            "name": c.name,
            "enabled": c.enabled,
            "active_media_reference_key": "MAIN",
            "media_references": { "MAIN": {
                "OTIO_SCHEMA": "ExternalReference.1",
                "target_url": t.base.as_deref().and_then(|b| file.path.strip_prefix(b).ok()).unwrap_or(&file.path).display().to_string(),
                "available_range": range(0, rate.convert(file.frames, native), native),
                "media_reference_mask": null,
                "metadata": {},
            } },
            "source_range": range(from, length, native),
            "effects": if warped { json!([{ "OTIO_SCHEMA": "LinearTimeWarp.1", "name": "变速", "enabled": true, "time_scalar": c.speed }]) } else { json!([]) },
            "markers": [],
            "metadata": { "yunxin": meta },
        })
    };
    let track = |tr: &PTrack, kind: &str| -> Value {
        let mut children = Vec::new();
        let mut cursor = 0;
        for c in &tr.clips {
            if c.start > cursor {
                children.push(json!({ "OTIO_SCHEMA": "Gap.1", "name": "Gap", "enabled": true, "source_range": range(0, c.start - cursor, rate), "metadata": {} }));
            }
            children.push(clip(c));
            cursor = cursor.max(c.end);
        }
        json!({
            "OTIO_SCHEMA": "Track.1", "name": tr.name, "kind": kind, "enabled": tr.enabled, "children": children, "markers": [],
            "metadata": { "yunxin": { "enabled": tr.enabled, "source_track": tr.source } },
        })
    };
    let tracks: Vec<Value> = t.video.iter().map(|tr| track(tr, "Video")).chain(t.audio.iter().map(|tr| track(tr, "Audio"))).collect();
    json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": t.name,
        "global_start_time": time(0, rate),
        "source_range": null,
        "markers": markers,
        "metadata": { "yunxin": { "stage": { "w": t.width, "h": t.height }, "fps": rate.fps() } },
        "tracks": { "OTIO_SCHEMA": "Stack.1", "name": "Tracks", "children": tracks, "markers": markers, "metadata": {} },
    })
}
