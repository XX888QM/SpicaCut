
use crate::error::Result;
use crate::model::{Id, Project};
use crate::ops::{apply, Op};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub label: String,
    pub ops: Vec<Op>,
}

#[derive(Clone, Debug)]
pub struct Editor {
    pub project: Project,
    undo: Vec<Step>,
    redo: Vec<Step>,
    pushes: u64,
    discarded: usize,
    pub limit: usize,
}

impl Editor {
    pub fn new(project: Project) -> Self {
        Self::with_history(project, Vec::new(), Vec::new())
    }

    pub fn with_history(project: Project, mut undo: Vec<Step>, mut redo: Vec<Step>) -> Self {
        for op in undo.iter_mut().chain(&mut redo).flat_map(|s| &mut s.ops) {
            if let Op::Patch(patch) = op {
                crate::edit::repair_styles(&mut patch.tracks);
                for body in patch.timelines.iter_mut().flatten().filter_map(|t| t.body.as_mut()) {
                    crate::edit::repair_styles(&mut body.tracks);
                }
            }
        }
        Editor { project, undo, redo, pushes: 0, discarded: 0, limit: 300 }
    }

    pub fn history(&self) -> (&[Step], &[Step]) {
        (&self.undo, &self.redo)
    }

    pub fn depth(&self) -> usize {
        self.undo.len()
    }

    pub fn push_count(&self) -> u64 {
        self.pushes
    }

    pub fn rename_project(&mut self, name: String) {
        for op in self.undo.iter_mut().chain(&mut self.redo).flat_map(|step| &mut step.ops) {
            if let Op::Patch(patch) = op {
                if let Some(head) = &mut patch.head {
                    if head.name == self.project.name {
                        head.name.clone_from(&name);
                    }
                }
            }
        }
        self.project.name = name;
    }

    pub fn history_position(&self) -> usize {
        self.discarded + self.undo.len()
    }

    pub fn trim_history(&mut self) {
        let removed = self.undo.len().saturating_sub(self.limit);
        self.undo.drain(..removed);
        self.discarded += removed;
    }

    pub fn apply(&mut self, ops: &[Op], label: impl Into<String>) -> Result<Vec<Id>> {
        let done = apply(&self.project, ops)?;
        if done.project != self.project {
            self.project = done.project;
            self.undo.push(Step { label: label.into(), ops: done.inverse });
            self.pushes += 1;
            self.trim_history();
            self.redo.clear();
        }
        Ok(done.created)
    }

    pub fn squash(&mut self, from: usize, label: impl Into<String>) -> bool {
        if from + 1 >= self.undo.len() {
            return false;
        }
        let ops = self.undo.drain(from..).rev().flat_map(|s| s.ops).collect();
        self.undo.push(Step { label: label.into(), ops });
        true
    }

    pub fn undo(&mut self) -> Result<Option<String>> {
        Self::step(&mut self.project, &mut self.undo, &mut self.redo)
    }

    pub fn redo(&mut self) -> Result<Option<String>> {
        Self::step(&mut self.project, &mut self.redo, &mut self.undo)
    }

    fn step(p: &mut Project, from: &mut Vec<Step>, to: &mut Vec<Step>) -> Result<Option<String>> {
        let Some(s) = from.pop() else { return Ok(None) };
        let done = match apply(p, &s.ops) {
            Ok(d) => d,
            Err(e) => {
                from.push(s);
                return Err(e);
            }
        };
        *p = done.project;
        to.push(Step { label: s.label.clone(), ops: done.inverse });
        Ok(Some(s.label))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }
}
