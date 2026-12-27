
use crate::dirs::{now_ms, write_atomic};
use crate::error::{CmdError, Res};
use crate::App;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub created_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folders {
    pub folders: Vec<Folder>,
    pub placed: BTreeMap<String, String>,
}

static WRITING: Mutex<()> = Mutex::new(());

fn file(app: &App) -> std::path::PathBuf {
    app.dirs.data.join("folders.json")
}

fn load(path: &Path) -> Res<Folders> {
    let mut f: Folders = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Folders::default()),
        Err(e) => return Err(e.into()),
    };
    let ids: Vec<String> = f.folders.iter().map(|x| x.id.clone()).collect();
    f.placed.retain(|_, folder| ids.contains(folder));
    Ok(f)
}

fn clean_name(name: &str) -> Res<String> {
    let n: String = name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
    if n.is_empty() {
        return Err(CmdError::invalid("文件夹名不能是空的"));
    }
    Ok(n)
}

fn change<T>(app: &App, f: impl FnOnce(&mut Folders) -> Res<T>) -> Res<(T, Folders)> {
    let _w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = file(app);
    let mut all = load(&path)?;
    let out = f(&mut all)?;
    std::fs::create_dir_all(&app.dirs.data)?;
    write_atomic(&path, &serde_json::to_vec_pretty(&all)?)?;
    Ok((out, all))
}

fn find<'a>(all: &'a mut Folders, id: &str) -> Res<&'a mut Folder> {
    all.folders.iter_mut().find(|x| x.id == id).ok_or_else(|| CmdError::not_found("这个文件夹已经没有了"))
}

fn taken(all: &Folders, name: &str, except: &str) -> Res<()> {
    if all.folders.iter().any(|x| x.name == name && x.id != except) {
        return Err(CmdError::invalid(format!("已经有叫「{name}」的文件夹了")));
    }
    Ok(())
}

pub fn list(app: &App) -> Res<Folders> {
    load(&file(app))
}

pub fn create(app: &App, name: &str) -> Res<Folders> {
    let name = clean_name(name)?;
    Ok(change(app, |all| {
        taken(all, &name, "")?;
        let mut stamp = now_ms();
        while all.folders.iter().any(|x| x.id == format!("f{stamp}")) {
            stamp += 1;
        }
        all.folders.push(Folder { id: format!("f{stamp}"), name, created_at: now_ms() });
        Ok(())
    })?
    .1)
}

pub fn rename(app: &App, folder: &str, name: &str) -> Res<Folders> {
    let name = clean_name(name)?;
    Ok(change(app, |all| {
        taken(all, &name, folder)?;
        find(all, folder)?.name = name;
        Ok(())
    })?
    .1)
}

pub fn delete(app: &App, folder: &str) -> Res<Folders> {
    let alive: Vec<String> = app.store.list().into_iter().map(|p| p.id).collect();
    Ok(change(app, |all| {
        let name = find(all, folder)?.name.clone();
        let n = all.placed.iter().filter(|(p, f)| *f == folder && alive.contains(p)).count();
        if n > 0 {
            return Err(CmdError::invalid(format!("「{name}」里还有 {n} 个草稿，先把它们移出来再删")));
        }
        all.folders.retain(|x| x.id != folder);
        all.placed.retain(|_, f| f != folder);
        Ok(())
    })?
    .1)
}

pub fn place(app: &App, ids: &[String], folder: Option<&str>) -> Res<Folders> {
    for id in ids {
        app.store.info(id)?;
    }
    Ok(change(app, |all| {
        if let Some(f) = folder {
            find(all, f)?;
        }
        for id in ids {
            match folder {
                Some(f) => all.placed.insert(id.clone(), f.to_string()),
                None => all.placed.remove(id),
            };
        }
        Ok(())
    })?
    .1)
}
