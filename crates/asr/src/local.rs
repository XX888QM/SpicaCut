
use crate::align::{by_pauses, fill, segments, times_of, words_of_grid, Token};
use crate::text::tokens_of;
use crate::voice::{levels, measure, read_wav, write_wav, Voice, RATE};
use crate::{to_chars, Char, Engine, Error, Job, Range};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

pub const MODEL_FILES: [&str; 4] = ["conv_frontend.onnx", "encoder.int8.onnx", "decoder.int8.onnx", "tokenizer"];
const BATCH: usize = 8;

#[derive(Debug, Clone)]
pub struct Local {
    pub bin: PathBuf,
    pub model: PathBuf,
    pub vad: PathBuf,
    pub fa: Option<PathBuf>,
    pub hotwords: String,
    pub threads: usize,
    pub temp: PathBuf,
}

pub fn model_dir(root: &Path) -> PathBuf {
    let dir = root.join("识别模型");
    let installed = |p: &Path| {
        std::fs::read_dir(p).ok()?.flatten().map(|e| e.path())
            .filter(|d| MODEL_FILES.iter().all(|f| d.join(f).exists()) && d.join("tokenizer/vocab.json").is_file())
            .max()
    };
    if dir.is_dir() {
        return installed(&dir).unwrap_or(dir);
    }
    std::fs::read_dir(root).into_iter().flatten().flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with("模型"))
        .filter_map(|e| installed(&e.path()))
        .max()
        .unwrap_or(dir)
}

fn exe(bin: &Path, name: &str) -> PathBuf {
    bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

impl Local {
    pub fn new(bin: &Path, model: &Path, vad: &Path, fa: Option<&Path>) -> Result<Self, Error> {
        let need: Vec<PathBuf> = ["sherpa-onnx-offline", "sherpa-onnx-vad"]
            .iter()
            .map(|n| exe(bin, n))
            .chain(MODEL_FILES.iter().map(|f| model.join(f)))
            .chain([model.join("tokenizer").join("vocab.json"), vad.to_path_buf()])
            .collect();
        if let Some(miss) = need.iter().find(|f| !f.exists()) {
            return Err(Error::Other(format!("语音识别文件不全，缺 {}", miss.display())));
        }
        let fa = fa
            .filter(|d| d.join("final.alimdl").exists() && d.join("lexicon.txt").exists() && exe(bin, "sherpa-onnx-fa").exists())
            .map(Path::to_path_buf);
        let cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
        Ok(Local { bin: bin.into(), model: model.into(), vad: vad.into(), fa, hotwords: String::new(), threads: cpus.min(8), temp: std::env::temp_dir() })
    }

    fn model_args(&self, help: &str) -> Result<Vec<String>, Error> {
        let flags: std::collections::HashSet<_> = help.lines().filter_map(|l| l.split_whitespace().next()).filter(|s| s.starts_with("--")).collect();
        let mut prefixes = flags.iter().filter_map(|s| s.strip_suffix("-conv-frontend")).filter(|prefix| {
            ["encoder", "decoder", "tokenizer", "max-new-tokens", "max-total-len", "hotwords"].iter().all(|k| flags.contains(format!("{prefix}-{k}").as_str()))
        });
        let prefix = match (prefixes.next(), prefixes.next()) {
            (Some(p), None) => p,
            _ => return Err(Error::Other("识别程序与本机模型不匹配，请在设置中核对安装包".into())),
        };
        let mut a: Vec<String> = ["conv-frontend", "encoder", "decoder", "tokenizer"]
            .iter()
            .zip(MODEL_FILES)
            .map(|(k, f)| format!("{prefix}-{k}={}", self.model.join(f).display()))
            .collect();
        a.extend([format!("{prefix}-max-new-tokens=512"), format!("{prefix}-max-total-len=1024")]);
        if !self.hotwords.is_empty() {
            a.push(format!("{prefix}-hotwords={}", self.hotwords));
        }
        a.push(format!("--num-threads={}", self.threads));
        a.push("--print-args=false".into());
        Ok(a)
    }
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn call(cmd: &Path, args: &[String], tmp: &Path, job: &Job) -> Result<(String, String), Error> {
    job.check()?;
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let (o, e) = (tmp.join(format!("out{n}.txt")), tmp.join(format!("err{n}.txt")));
    let io = |p: &Path| std::fs::File::create(p).map_err(|x| Error::Other(format!("写不了临时文件：{x}")));
    let name = cmd.file_name().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let mut child = Command::new(cmd)
        .args(args)
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::null())
        .stdout(io(&o)?)
        .stderr(io(&e)?)
        .spawn()
        .map_err(|x| Error::Other(format!("{name} 启动不了：{x}")))?;
    let status = loop {
        if job.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(x) => return Err(Error::Other(format!("{name}：{x}"))),
        }
    };
    let read = |p: &Path| String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned();
    let (out, err) = (read(&o), read(&e));
    let _ = (std::fs::remove_file(&o), std::fs::remove_file(&e));
    if !status.success() {
        let last = err.trim().lines().last().unwrap_or("").chars().rev().take(200).collect::<Vec<_>>();
        let last: String = last.into_iter().rev().collect();
        return Err(Error::Other(format!("{name}：{}", if last.is_empty() { status.to_string() } else { last })));
    }
    Ok((out, err))
}

impl Local {
    fn cut(&self, x: &[f32], list: &[Range], name: &str, tmp: &Path) -> Result<Vec<PathBuf>, Error> {
        list.iter()
            .enumerate()
            .map(|(i, &(a, b))| {
                let f = tmp.join(format!("{name}{i}.wav"));
                let (s, e) = ((a * RATE as f64).round() as usize, ((b * RATE as f64).round() as usize).min(x.len()));
                write_wav(&f, &x[s.min(e)..e])?;
                Ok(f)
            })
            .collect()
    }

    fn recognize(&self, model: &[String], files: &[PathBuf], tmp: &Path, job: &Job, step: impl Fn(usize)) -> Result<Vec<Vec<(String, String)>>, Error> {
        let mut out = vec![];
        for some in files.chunks(BATCH) {
            let mut args = model.to_vec();
            args.extend(some.iter().map(|f| f.display().to_string()));
            let (said, _) = call(&exe(&self.bin, "sherpa-onnx-offline"), &args, tmp, job)?;
            let lines: Vec<_> = said
                .lines()
                .filter(|l| l.starts_with('{'))
                .map(|l| {
                    let v: serde_json::Value = serde_json::from_str(l).unwrap_or_default();
                    tokens_of(v["text"].as_str().unwrap_or(""))
                })
                .collect();
            if lines.len() != some.len() {
                return Err(Error::Other("认字的程序没把话说完".into()));
            }
            out.extend(lines);
            step(out.len());
        }
        Ok(out)
    }

    fn align_one(&self, fa: &Path, i: usize, wav: &Path, part: &[Token], tmp: &Path, job: &Job) -> Result<Vec<Option<Range>>, Error> {
        let (text, grid) = (tmp.join(format!("t{i}.txt")), tmp.join(format!("t{i}.TextGrid")));
        let words: Vec<&str> = part.iter().map(|t| t.t.as_str()).collect();
        std::fs::write(&text, words.join(" ")).map_err(|e| Error::Other(format!("写不了临时文件：{e}")))?;
        let p = |k: &str, v: &Path| format!("--{k}={}", v.display());
        let args = vec![
            p("model-dir", fa),
            p("lexicon", &fa.join("lexicon.txt")),
            p("wav", wav),
            p("text-file", &text),
            p("out", &grid),
            "--retry-beam=100".into(),
            "--print-args=false".into(),
        ];
        call(&exe(&self.bin, "sherpa-onnx-fa"), &args, tmp, job)?;
        let g = std::fs::read_to_string(&grid).map_err(|e| Error::Other(format!("对时间没出结果：{e}")))?;
        Ok(times_of(&words, &words_of_grid(&g)))
    }

    pub fn hear(&self, x: &[f32], job: &Job) -> Result<Vec<Char>, Error> {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = Temp(self.temp.join(format!("yunxin-asr-{}-{n}", std::process::id())));
        std::fs::create_dir_all(&tmp.0).map_err(|e| Error::Other(format!("建不了临时目录：{e}")))?;
        let tmp = &tmp.0;
        let v = Voice::new(measure(x));

        job.report(0.0, "找有人说话的地方");
        let wav = tmp.join("audio.wav");
        write_wav(&wav, x)?;
        let vad_args = vec![
            format!("--silero-vad-model={}", self.vad.display()),
            "--silero-vad-threshold=0.3".into(),
            "--print-args=false".into(),
            wav.display().to_string(),
            tmp.join("vad.wav").display().to_string(),
        ];
        let (_, said) = call(&exe(&self.bin, "sherpa-onnx-vad"), &vad_args, tmp, job)?;
        let talk: Vec<Range> = said
            .lines()
            .filter_map(|l| {
                let (a, b) = l.trim().split_once(" -- ")?;
                Some((a.parse().ok()?, b.parse().ok()?))
            })
            .collect();
        let segs: Vec<Range> = segments(&levels(x))
            .into_iter()
            .filter(|&(a, b)| talk.iter().map(|&(s, e)| (b.min(e) - a.max(s)).max(0.0)).sum::<f64>() > 0.2)
            .collect();
        if segs.is_empty() {
            job.report(1.0, "完成");
            return Ok(vec![]);
        }

        job.report(0.05, "认字");
        let files = self.cut(x, &segs, "s", tmp)?;
        let total = segs.len() as f64;
        let (out, err) = call(&exe(&self.bin, "sherpa-onnx-offline"), &["--help".into()], tmp, job)?;
        let model = self.model_args(&format!("{out}\n{err}"))?;
        let heard = self.recognize(&model, &files, tmp, job, |k| job.report(0.05 + 0.45 * k as f64 / total, "认字"))?;
        let mut parts: Vec<Vec<Token>> = heard.into_iter().map(|l| l.into_iter().map(|(t, m)| Token::new(&t, &m)).collect()).collect();
        if parts.iter().all(Vec::is_empty) {
            job.report(1.0, "完成");
            return Ok(vec![]);
        }

        if let Some(fa) = &self.fa {
            job.report(0.5, "对时间");
            let todo: Vec<usize> = (0..parts.len()).filter(|&i| !parts[i].is_empty()).collect();
            let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let results = Mutex::new(vec![]);
            let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(6);
            std::thread::scope(|s| {
                for _ in 0..workers {
                    s.spawn(|| {
                        while let Some(&i) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                            let r = self.align_one(fa, i, &files[i], &parts[i], tmp, job);
                            let k = done.fetch_add(1, Ordering::Relaxed) + 1;
                            job.report(0.5 + 0.45 * k as f64 / todo.len() as f64, "对时间");
                            results.lock().unwrap().push((i, r));
                        }
                    });
                }
            });
            for (i, r) in results.into_inner().unwrap() {
                match r {
                    Ok(times) => {
                        for (t, r) in parts[i].iter_mut().zip(times) {
                            if let Some((a, b)) = r {
                                (t.s, t.e) = (segs[i].0 + a, segs[i].0 + b);
                            }
                        }
                    }
                    Err(Error::Cancelled) => return Err(Error::Cancelled),
                    Err(e) => eprintln!("对时间：第 {i} 段没对上，按声音摊：{e}"),
                }
            }
        }
        job.check()?;
        job.report(0.95, "整理时间");
        by_pauses(&mut parts, &segs, &v, |islands| {
            let files = self.cut(x, islands, "i", tmp)?;
            Ok(self.recognize(&model, &files, tmp, job, |_| {})?.into_iter().map(|l| l.into_iter().map(|w| w.0).collect()).collect())
        })?;
        for (p, &(a, b)) in parts.iter_mut().zip(&segs) {
            fill(p, a, b, &v);
        }
        job.report(1.0, "完成");
        Ok(to_chars(parts.into_iter().flatten()))
    }
}

impl Engine for Local {
    fn transcribe(&self, wav: &Path, job: &Job) -> Result<Vec<Char>, Error> {
        self.hear(&read_wav(wav)?, job)
    }
    fn estimate(&self, seconds: f64) -> f64 {
        (6.0 + seconds * 0.12).round()
    }
}

#[cfg(test)]
mod props_talk_asr {
    use super::*;

    #[test]
    fn hotwords_reach_the_recognizer_command_line_unchanged() {
        let d = std::env::temp_dir().join(format!("yx-props-local-{}", std::process::id()));
        let (bin, model) = (d.join("bin"), d.join("旧模型/v1"));
        std::fs::create_dir_all(model.join("tokenizer")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        for f in ["sherpa-onnx-offline", "sherpa-onnx-vad"] {
            std::fs::write(exe(&bin, f), b"").unwrap();
        }
        for f in ["conv_frontend.onnx", "encoder.int8.onnx", "decoder.int8.onnx"] {
            std::fs::write(model.join(f), b"").unwrap();
        }
        std::fs::write(model.join("tokenizer").join("vocab.json"), b"{}").unwrap();
        std::fs::write(d.join("vad.onnx"), b"").unwrap();
        let base = Local::new(&bin, &model, &d.join("vad.onnx"), None).unwrap();
        assert_eq!(model_dir(&d), model);
        let new_dir = d.join("识别模型");
        std::fs::rename(d.join("旧模型"), &new_dir).unwrap();
        assert_eq!(model_dir(&d), new_dir.join("v1"));
        let help = ["conv-frontend", "encoder", "decoder", "tokenizer", "max-new-tokens", "max-total-len", "hotwords"]
            .map(|key| format!("  --local-{key}  : test")).join("\n");
        assert!(base.model_args("--other-conv-frontend").is_err());
        assert!(base.model_args(&format!("{help}\n{}", help.replace("local", "other"))).is_err());
        let cases = ["", "云鑫", "星河租车,云鑫,BC", "带 空格,和=等号", "中文，全角逗号"];
        for (i, hot) in cases.iter().enumerate() {
            let args = Local { hotwords: hot.to_string(), threads: 3, ..base.clone() }.model_args(&help).unwrap();
            let got: Vec<&String> = args.iter().filter(|a| a.starts_with("--") && a.contains("-hotwords=")).collect();
            if hot.is_empty() {
                assert!(got.is_empty(), "case {i}: 没热词却传了 {got:?}");
            } else {
                assert_eq!(got.len(), 1, "case {i}: {got:?}");
                assert_eq!(got[0].split_once('=').unwrap().1, *hot, "case {i}");
            }
            assert!(args.iter().any(|a| a == "--num-threads=3"), "case {i}");
        }
        std::fs::remove_dir_all(&d).ok();
    }
}
