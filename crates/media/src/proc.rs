
use crate::{MediaError, Result};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;

pub(crate) struct Proc {
    pub child: Child,
    err: Option<JoinHandle<String>>,
}

impl Proc {
    pub fn spawn(mut cmd: Command, stdin: bool) -> Result<Proc> {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd.stdin(if stdin { Stdio::piped() } else { Stdio::null() });
        let mut child = cmd.spawn().map_err(|e| MediaError::NotFound(format!("{:?}: {e}", cmd.get_program())))?;
        let mut stderr = child.stderr.take().expect("stderr piped");
        let err = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            let s = String::from_utf8_lossy(&buf);
            let tail: String = s.chars().rev().take(2000).collect();
            tail.chars().rev().collect::<String>().trim().to_string()
        });
        Ok(Proc { child, err: Some(err) })
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.child.stdin.take());
        let status = self.child.wait()?;
        let err = self.err.take().and_then(|h| h.join().ok()).unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(MediaError::Ffmpeg(if err.is_empty() { status.to_string() } else { err }))
        }
    }

    pub fn kill_and_stderr(mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.err.take().and_then(|h| h.join().ok()).unwrap_or_default()
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if self.err.is_some() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

pub(crate) fn run(cmd: Command) -> Result<Vec<u8>> {
    let mut p = Proc::spawn(cmd, false)?;
    let mut out = Vec::new();
    p.child.stdout.take().expect("stdout piped").read_to_end(&mut out)?;
    p.finish()?;
    Ok(out)
}
