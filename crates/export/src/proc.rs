
use crate::{ExportError, Result};
use std::io::Read;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::JoinHandle;

pub(crate) struct Proc {
    pub child: Child,
    err: Option<JoinHandle<String>>,
}

impl Proc {
    pub fn spawn(mut cmd: Command, stdin: bool) -> Result<Proc> {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        cmd.stdin(if stdin { Stdio::piped() } else { Stdio::null() });
        let mut child = cmd.spawn().map_err(|e| ExportError::NotFound(format!("{:?}: {e}", cmd.get_program())))?;
        let mut stderr = child.stderr.take().expect("stderr piped");
        let err = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            let s = String::from_utf8_lossy(&buf);
            let tail: Vec<char> = s.chars().rev().take(3000).collect();
            tail.into_iter().rev().collect::<String>().trim().to_string()
        });
        Ok(Proc { child, err: Some(err) })
    }

    pub fn stdin(&mut self) -> &mut ChildStdin {
        self.child.stdin.as_mut().expect("stdin piped")
    }

    pub fn finish(mut self) -> Result<String> {
        drop(self.child.stdin.take());
        let status = self.child.wait()?;
        let err = self.err.take().and_then(|h| h.join().ok()).unwrap_or_default();
        if status.success() {
            Ok(err)
        } else {
            Err(ExportError::Ffmpeg(if err.is_empty() { status.to_string() } else { err }))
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

pub(crate) fn run(cmd: Command) -> Result<String> {
    Proc::spawn(cmd, false)?.finish()
}
