
use crate::plan::{File, Motion, PClip, PTrack, Plan, Rate, MAX_GAIN};
use crate::{file_url, num, xml_escape};
use std::collections::{HashMap, HashSet};

fn b(v: bool) -> &'static str {
    if v {
        "TRUE"
    } else {
        "FALSE"
    }
}

fn path_url(p: &std::path::Path) -> String {
    let u = file_url(p);
    match u.strip_prefix("file:///") {
        Some(rest) => format!("file://localhost/{rest}"),
        None => u,
    }
}

fn rate_xml(r: Rate, pad: &str) -> String {
    format!("{pad}<rate>\n{pad}  <timebase>{}</timebase>\n{pad}  <ntsc>{}</ntsc>\n{pad}</rate>", r.base, b(r.ntsc))
}

fn timecode_xml(r: Rate, pad: &str) -> String {
    [
        format!("{pad}<timecode>"),
        rate_xml(r, &format!("{pad}  ")),
        format!("{pad}  <string>00:00:00:00</string>"),
        format!("{pad}  <frame>0</frame>"),
        format!("{pad}  <displayformat>NDF</displayformat>"),
        format!("{pad}</timecode>"),
    ]
    .join("\n")
}

fn file_xml(f: &File, rate: Rate, pad: &str) -> String {
    let native = f.native.unwrap_or(rate);
    let mut l = vec![
        format!("{pad}<file id=\"{}\">", xml_escape(&f.id)),
        format!("{pad}  <name>{}</name>", xml_escape(&f.name)),
        format!("{pad}  <pathurl>{}</pathurl>", xml_escape(&path_url(&f.path))),
        rate_xml(native, &format!("{pad}  ")),
        format!("{pad}  <duration>{}</duration>", rate.convert(f.frames, native)),
        timecode_xml(native, &format!("{pad}  ")),
        format!("{pad}  <media>"),
    ];
    if let Some(v) = &f.video {
        l.extend([
            format!("{pad}    <video>"),
            format!("{pad}      <samplecharacteristics>"),
            rate_xml(native, &format!("{pad}        ")),
            format!("{pad}        <width>{}</width>", v.w),
            format!("{pad}        <height>{}</height>", v.h),
            format!("{pad}        <anamorphic>FALSE</anamorphic>"),
            format!("{pad}        <pixelaspectratio>square</pixelaspectratio>"),
            format!("{pad}        <fielddominance>none</fielddominance>"),
            format!("{pad}      </samplecharacteristics>"),
            format!("{pad}    </video>"),
        ]);
    }
    if let Some((channels, sample_rate)) = f.audio {
        l.extend([
            format!("{pad}    <audio>"),
            format!("{pad}      <samplecharacteristics>"),
            format!("{pad}        <depth>16</depth>"),
            format!("{pad}        <samplerate>{sample_rate}</samplerate>"),
            format!("{pad}      </samplecharacteristics>"),
            format!("{pad}      <channelcount>{channels}</channelcount>"),
            format!("{pad}    </audio>"),
        ]);
    }
    l.extend([format!("{pad}  </media>"), format!("{pad}</file>")]);
    l.join("\n")
}

fn level_xml(gain: f64, pad: &str, keys: &[(i64, f64)]) -> String {
    let mut l = vec![
        format!("{pad}<filter>"),
        format!("{pad}  <effect>"),
        format!("{pad}    <name>Audio Levels</name>"),
        format!("{pad}    <effectid>audiolevels</effectid>"),
        format!("{pad}    <effectcategory>audiolevels</effectcategory>"),
        format!("{pad}    <effecttype>audiolevels</effecttype>"),
        format!("{pad}    <mediatype>audio</mediatype>"),
        format!("{pad}    <parameter>"),
        format!("{pad}      <parameterid>level</parameterid>"),
        format!("{pad}      <name>Level</name>"),
        format!("{pad}      <valuemin>0</valuemin>"),
        format!("{pad}      <valuemax>{MAX_GAIN}</valuemax>"),
        format!("{pad}      <value>{}</value>", num(gain)),
    ];
    for (when, value) in keys {
        l.extend([
            format!("{pad}      <keyframe>"),
            format!("{pad}        <when>{when}</when>"),
            format!("{pad}        <value>{}</value>", num(*value)),
            format!("{pad}      </keyframe>"),
        ]);
    }
    l.extend([format!("{pad}    </parameter>"), format!("{pad}  </effect>"), format!("{pad}</filter>")]);
    l.join("\n")
}

fn motion_xml(m: &Motion, pad: &str) -> String {
    [
        "<filter>", "  <effect>", "    <name>Basic Motion</name>", "    <effectid>basic</effectid>", "    <effectcategory>motion</effectcategory>",
        "    <effecttype>motion</effecttype>", "    <mediatype>video</mediatype>", "    <parameter>", "      <parameterid>scale</parameterid>",
        "      <name>Scale</name>", "      <valuemin>0</valuemin>", "      <valuemax>1000</valuemax>",
    ]
    .iter()
    .map(|s| format!("{pad}{s}"))
    .chain([
        format!("{pad}      <value>{}</value>", num(m.scale)),
        format!("{pad}    </parameter>"),
        format!("{pad}    <parameter>"),
        format!("{pad}      <parameterid>center</parameterid>"),
        format!("{pad}      <name>Center</name>"),
        format!("{pad}      <value>"),
        format!("{pad}        <horiz>{}</horiz>", num(m.h)),
        format!("{pad}        <vert>{}</vert>", num(m.v)),
        format!("{pad}      </value>"),
        format!("{pad}    </parameter>"),
        format!("{pad}  </effect>"),
        format!("{pad}</filter>"),
    ])
    .collect::<Vec<_>>()
    .join("\n")
}

fn speed_xml(speed: f64, media: &str, pad: &str) -> String {
    let mut l = vec![
        format!("{pad}<filter>"),
        format!("{pad}  <effect>"),
        format!("{pad}    <name>Time Remap</name>"),
        format!("{pad}    <effectid>timeremap</effectid>"),
        format!("{pad}    <effectcategory>motion</effectcategory>"),
        format!("{pad}    <effecttype>motion</effecttype>"),
        format!("{pad}    <mediatype>{media}</mediatype>"),
    ];
    for (id, value) in [("variablespeed", "0".to_string()), ("speed", num(speed * 100.0)), ("reverse", "FALSE".into()), ("frameblending", "FALSE".into())] {
        l.extend([
            format!("{pad}    <parameter authoringApp=\"PremierePro\">"),
            format!("{pad}      <parameterid>{id}</parameterid>"),
            format!("{pad}      <name>{id}</name>"),
            format!("{pad}      <value>{value}</value>"),
            format!("{pad}    </parameter>"),
        ]);
    }
    l.extend([format!("{pad}  </effect>"), format!("{pad}</filter>")]);
    l.join("\n")
}

struct Item<'a> {
    c: &'a PClip,
    id: String,
    link: Option<String>,
}

struct XTrack<'a> {
    t: &'a PTrack,
    clips: Vec<Item<'a>>,
    channel: Option<(usize, usize)>,
}

pub(crate) fn document(plans: &[Plan], name: &str) -> String {
    let mut l = vec!["<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(), "<!DOCTYPE xmeml>".into(), "<xmeml version=\"4\">".into()];
    if plans.len() > 1 {
        l.extend(["  <project>".into(), format!("    <name>{}</name>", xml_escape(name)), "    <children>".into()]);
    }
    for (i, plan) in plans.iter().enumerate() {
        l.extend(sequence(plan, i + 1));
    }
    if plans.len() > 1 {
        l.extend(["    </children>".into(), "  </project>".into()]);
    }
    l.extend(["</xmeml>".into(), String::new()]);
    l.join("\n")
}

fn sequence(t: &Plan, index: usize) -> Vec<String> {
    let rate = t.rate;
    let channels_of = |c: &PClip| t.file(c).audio.map_or(1, |a| a.0 as usize);
    let video: Vec<XTrack> = t
        .video
        .iter()
        .map(|tr| XTrack { t: tr, clips: tr.clips.iter().map(|c| Item { c, id: c.id.clone(), link: c.link.clone() }).collect(), channel: None })
        .collect();
    let audio: Vec<XTrack> = t
        .audio
        .iter()
        .flat_map(|tr| {
            let count = tr.clips.iter().map(channels_of).fold(1, usize::max);
            if count > 2 {
                return vec![XTrack { t: tr, clips: tr.clips.iter().map(|c| Item { c, id: c.id.clone(), link: c.link.clone() }).collect(), channel: None }];
            }
            (1..=count)
                .map(|index| XTrack {
                    t: tr,
                    clips: tr
                        .clips
                        .iter()
                        .filter(|c| channels_of(c) >= index)
                        .map(|c| match channels_of(c) {
                            2 => Item { c, id: if index == 1 { c.id.clone() } else { format!("{}-ch2", c.id) }, link: Some(c.link.clone().unwrap_or_else(|| c.id.clone())) },
                            _ => Item { c, id: c.id.clone(), link: c.link.clone() },
                        })
                        .collect(),
                    channel: Some((index, count)),
                })
                .collect()
        })
        .collect();

    let mut groups: HashMap<&str, Vec<(&str, &str, usize, usize)>> = HashMap::new();
    for (media, tracks) in [("video", &video), ("audio", &audio)] {
        for (ti, tr) in tracks.iter().enumerate() {
            for (ci, it) in tr.clips.iter().enumerate() {
                if let Some(l) = &it.link {
                    groups.entry(l.as_str()).or_default().push((it.id.as_str(), media, ti + 1, ci + 1));
                }
            }
        }
    }

    let mut written: HashSet<&str> = HashSet::new();
    let mut clip_xml = |it: &Item, media: &str, pad: &str, channel: Option<(usize, usize)>| -> String {
        let c = it.c;
        let file = t.file(c);
        let native = file.native.unwrap_or(rate);
        let src = |f: i64| rate.convert(f, native);
        let channel_type = match channel {
            Some(_) => format!(" premiereChannelType=\"{}\"", if channels_of(c) == 1 { "mono" } else { "stereo" }),
            None => String::new(),
        };
        let mut l = vec![
            format!("{pad}<clipitem id=\"{}\"{channel_type}>", xml_escape(&it.id)),
            format!("{pad}  <name>{}</name>", xml_escape(&c.name)),
            format!("{pad}  <enabled>{}</enabled>", b(c.enabled)),
            format!("{pad}  <duration>{}</duration>", src(file.frames)),
            rate_xml(native, &format!("{pad}  ")),
            format!("{pad}  <start>{}</start>", c.start),
            format!("{pad}  <end>{}</end>", c.end),
            format!("{pad}  <in>{}</in>", src(c.src_in)),
            format!("{pad}  <out>{}</out>", src(c.src_out)),
        ];
        if media == "video" {
            let alpha = file.video.as_ref().is_some_and(|v| v.alpha);
            l.extend([
                format!("{pad}  <alphatype>{}</alphatype>", if alpha { "straight" } else { "none" }),
                format!("{pad}  <pixelaspectratio>square</pixelaspectratio>"),
                format!("{pad}  <anamorphic>FALSE</anamorphic>"),
            ]);
        }
        if written.insert(file.id.as_str()) {
            l.push(file_xml(file, rate, &format!("{pad}  ")));
        } else {
            l.push(format!("{pad}  <file id=\"{}\"/>", xml_escape(&file.id)));
        }
        if media == "audio" {
            l.extend([
                format!("{pad}  <sourcetrack>"),
                format!("{pad}    <mediatype>audio</mediatype>"),
                format!("{pad}    <trackindex>{}</trackindex>", channel.map_or(1, |ch| ch.0)),
                format!("{pad}  </sourcetrack>"),
            ]);
            if c.gain.is_some() || !c.levels.is_empty() {
                let speed = c.speed.unwrap_or(1.0);
                let keys: Vec<(i64, f64)> = c.levels.iter().map(|&(w, v)| (crate::plan::js_round((c.src_in as f64 + w as f64 * speed) / rate.fps() * native.fps()), v)).collect();
                l.push(level_xml(c.gain.unwrap_or(1.0), &format!("{pad}  "), &keys));
            }
        } else if let Some(m) = &c.motion {
            l.push(motion_xml(m, &format!("{pad}  ")));
        }
        if let Some(s) = c.speed.filter(|s| (s - 1.0).abs() > 1e-6) {
            l.push(speed_xml(s, media, &format!("{pad}  ")));
        }
        if let Some(group) = it.link.as_deref().and_then(|g| groups.get(g)).filter(|g| g.len() > 1) {
            for (id, m, track, index) in group {
                l.extend([
                    format!("{pad}  <link>"),
                    format!("{pad}    <linkclipref>{}</linkclipref>", xml_escape(id)),
                    format!("{pad}    <mediatype>{m}</mediatype>"),
                    format!("{pad}    <trackindex>{track}</trackindex>"),
                    format!("{pad}    <clipindex>{index}</clipindex>"),
                ]);
                if *m == "audio" {
                    l.push(format!("{pad}    <groupindex>1</groupindex>"));
                }
                l.push(format!("{pad}  </link>"));
            }
        }
        l.push(format!("{pad}</clipitem>"));
        l.join("\n")
    };

    let mut track_xml = |tr: &XTrack, media: &str, pad: &str| -> String {
        let mut l = vec![match tr.channel {
            Some((index, count)) => format!(
                "{pad}<track currentExplodedTrackIndex=\"{}\" totalExplodedTrackCount=\"{count}\" premiereTrackType=\"{}\">",
                index - 1,
                if count == 1 { "Mono" } else { "Stereo" }
            ),
            None if media == "audio" => format!("{pad}<track premiereTrackType=\"Stereo\">"),
            None => format!("{pad}<track>"),
        }];
        if let Some((index, _)) = tr.channel {
            l.push(format!("{pad}  <outputchannelindex>{index}</outputchannelindex>"));
        }
        for it in &tr.clips {
            l.push(clip_xml(it, media, &format!("{pad}  "), tr.channel));
        }
        l.extend([format!("{pad}  <enabled>{}</enabled>", b(tr.t.enabled)), format!("{pad}  <locked>FALSE</locked>"), format!("{pad}</track>")]);
        l.join("\n")
    };

    let p = "        ";
    let exploded = audio.iter().any(|a| a.channel.is_some());
    let mut l = vec![
        format!("  <sequence id=\"sequence-{index}\"{}>", if exploded { " explodedTracks=\"true\"" } else { "" }),
        format!("    <name>{}</name>", xml_escape(&t.name)),
        format!("    <duration>{}</duration>", t.frames),
        rate_xml(rate, "    "),
        timecode_xml(rate, "    "),
        "    <in>-1</in>".into(),
        "    <out>-1</out>".into(),
        "    <media>".into(),
        "      <video>".into(),
        format!("{p}<format>"),
        format!("{p}  <samplecharacteristics>"),
        rate_xml(rate, &format!("{p}    ")),
        format!("{p}    <width>{}</width>", t.width),
        format!("{p}    <height>{}</height>", t.height),
        format!("{p}    <anamorphic>FALSE</anamorphic>"),
        format!("{p}    <pixelaspectratio>square</pixelaspectratio>"),
        format!("{p}    <fielddominance>none</fielddominance>"),
        format!("{p}  </samplecharacteristics>"),
        format!("{p}</format>"),
    ];
    for tr in &video {
        l.push(track_xml(tr, "video", p));
    }
    l.extend([
        "      </video>".to_string(),
        "      <audio>".into(),
        format!("{p}<numOutputChannels>2</numOutputChannels>"),
        format!("{p}<format>"),
        format!("{p}  <samplecharacteristics>"),
        format!("{p}    <depth>16</depth>"),
        format!("{p}    <samplerate>48000</samplerate>"),
        format!("{p}  </samplecharacteristics>"),
        format!("{p}</format>"),
    ]);
    if exploded {
        l.push(format!("{p}<outputs>"));
        for index in [1, 2] {
            l.push(format!("{p}  <group><index>{index}</index><numchannels>1</numchannels><downmix>0</downmix><channel><index>{index}</index></channel></group>"));
        }
        l.push(format!("{p}</outputs>"));
    }
    for tr in &audio {
        l.push(track_xml(tr, "audio", p));
    }
    l.extend(["      </audio>".to_string(), "    </media>".into(), "  </sequence>".into()]);
    l
}
