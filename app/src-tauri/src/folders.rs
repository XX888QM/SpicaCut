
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn app(t: &Path) -> App {
        let dirs = crate::dirs::Dirs::new(t.join("data"), t.join("cache"), &t.join("movies"));
        App::new(dirs, t.join("exe"), false, None, Arc::new(|_: &str, _| {})).unwrap()
    }

    #[test]
    fn folders_are_metadata_only() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(Some("探店"), crate::new_project).unwrap();
        let f = create(&a, " 门店 ").unwrap().folders[0].clone();
        assert_eq!(f.name, "门店");
        assert_eq!(create(&a, "门店").unwrap_err().code, "invalid");
        assert_eq!(create(&a, "  ").unwrap_err().code, "invalid");
        rename(&a, &f.id, "门店视频").unwrap();
        let got = place(&a, std::slice::from_ref(&d.id), Some(&f.id)).unwrap();
        assert_eq!(got.placed.get(&d.id), Some(&f.id));
        assert_eq!(a.store.info(&d.id).unwrap().dir, d.dir, "草稿文件夹不该挪");
        assert!(delete(&a, &f.id).unwrap_err().message.contains("还有 1 个草稿"));
        assert_eq!(place(&a, &["没有".into()], None).unwrap_err().code, "invalid");
        assert_eq!(place(&a, std::slice::from_ref(&d.id), Some("f0")).unwrap_err().code, "not_found");

        let b = app(t.path());
        assert_eq!(list(&b).unwrap().folders[0].name, "门店视频");
        place(&b, std::slice::from_ref(&d.id), None).unwrap();
        let left = delete(&b, &f.id).unwrap();
        assert!(left.folders.is_empty() && left.placed.is_empty());
    }

    #[test]
    fn invalid_metadata_is_not_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let a = app(temp.path());
        create(&a, "保留").unwrap();
        std::fs::write(file(&a), b"{").unwrap();
        assert!(list(&a).is_err());
        assert!(create(&a, "新建").is_err());
        assert_eq!(std::fs::read(file(&a)).unwrap(), b"{");
    }

    #[test]
    fn batch_move_checks_every_project_before_writing() {
        let temp = tempfile::tempdir().unwrap();
        let a = app(temp.path());
        let one = a.store.create(None, crate::new_project).unwrap();
        let two = a.store.create(None, crate::new_project).unwrap();
        let f = create(&a, "合集").unwrap().folders[0].id.clone();
        assert!(place(&a, &[one.id.clone(), "不存在".into()], Some(&f)).is_err());
        assert!(list(&a).unwrap().placed.is_empty());
        let ids = [one.id, two.id];
        let moved = place(&a, &ids, Some(&f)).unwrap();
        assert!(ids.iter().all(|id| moved.placed.get(id) == Some(&f)));
        assert!(place(&a, &ids, None).unwrap().placed.is_empty());
    }

    #[test]
    fn trashed_drafts_do_not_block_delete() {
        let t = tempfile::tempdir().unwrap();
        let a = app(t.path());
        let d = a.store.create(None, crate::new_project).unwrap();
        let f = create(&a, "旧的").unwrap().folders[0].id.clone();
        place(&a, std::slice::from_ref(&d.id), Some(&f)).unwrap();
        a.store.delete(&d.id).unwrap();
        assert!(delete(&a, &f).unwrap().placed.is_empty());
    }
}
