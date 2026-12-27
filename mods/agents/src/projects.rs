use crate::numbers::FOLDERS_KEPT;
use crate::words::list;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::env::home_dir;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Projects {
    known: Vec<String>,
    roots: HashMap<String, Option<String>>,
    file: PathBuf,
}

fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

fn find_root(folder: &str) -> Option<String> {
    let path = Path::new(folder);
    if !path.is_dir() {
        return None;
    }
    let home = home_dir().unwrap_or_default();
    path.ancestors()
        .take_while(|at| !same(&at.to_string_lossy(), &home.to_string_lossy()))
        .find(|at| at.join(".git").exists())
        .unwrap_or(path)
        .to_str()
        .map(str::to_owned)
}

impl Projects {
    pub fn open(folder: &Path, carried: &Value) -> Self {
        let file = folder.join("folders.json");
        let kept = fs::read(&file)
            .ok()
            .and_then(|kept| serde_json::from_slice::<Value>(&kept).ok())
            .unwrap_or_default();
        let mut projects = Self {
            known: list(&kept, "folders")
                .filter_map(|folder| folder.as_str().map(str::to_owned))
                .collect(),
            roots: HashMap::new(),
            file,
        };
        let carried =
            list(carried, "folders").filter_map(|folder| folder.as_str().map(str::to_owned));
        let all = projects
            .known
            .iter()
            .cloned()
            .chain(carried)
            .collect::<Vec<_>>();
        let known = projects.roots(all);
        projects.keep(known);
        projects
    }

    pub fn known(&self) -> &[String] {
        &self.known
    }

    pub fn root(&mut self, folder: &str) -> Option<String> {
        self.roots
            .entry(folder.to_owned())
            .or_insert_with(|| find_root(folder))
            .clone()
    }

    pub fn roots(&mut self, folders: Vec<String>) -> Vec<String> {
        let mut roots = Vec::<String>::new();
        for folder in folders {
            if let Some(root) = self.root(&folder)
                && !roots.iter().any(|known| same(known, &root))
            {
                roots.push(root);
            }
        }
        roots
    }

    pub fn forget_places(&mut self) {
        self.roots.clear();
    }

    pub fn remember<'a>(&mut self, folders: impl Iterator<Item = &'a str>) {
        let current = self.roots(folders.map(str::to_owned).collect());
        let mut known = current
            .iter()
            .filter(|folder| !self.known.iter().any(|known| same(known, folder)))
            .chain(&self.known)
            .cloned()
            .collect::<Vec<_>>();
        let mut at = 0;
        known.retain(|folder| {
            at += 1;
            at <= FOLDERS_KEPT || current.iter().any(|current| same(current, folder))
        });
        self.keep(known);
    }

    fn keep(&mut self, known: Vec<String>) {
        if known == self.known {
            return;
        }
        self.known = known;
        let draft = self.file.with_extension("draft");
        if let Err(error) = fs::write(&draft, json!({"folders": self.known}).to_string())
            .and_then(|()| fs::rename(&draft, &self.file))
        {
            eprintln!("The folders were not kept: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_are_kept_newest_first_and_only_while_they_are_there() {
        let work = std::env::temp_dir().join(format!("agents-projects-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        let folder = |name: &str| work.join(name).to_str().unwrap().to_owned();
        fs::create_dir_all(work.join("app/src/deep")).unwrap();
        fs::write(work.join("app/.git"), "gitdir: elsewhere").unwrap();
        for number in 0..14 {
            fs::create_dir_all(work.join(format!("old{number}"))).unwrap();
        }
        let carried = json!({"folders": [folder("old0"), folder("gone"), folder("OLD0")]});
        let mut projects = Projects::open(&work, &carried);
        assert_eq!(projects.known(), [folder("old0")]);
        projects.remember([folder("app\\src\\deep").as_str()].into_iter());
        assert_eq!(projects.known(), [folder("app"), folder("old0")]);
        assert_eq!(Projects::open(&work, &carried).known(), projects.known());
        let many = (0..14)
            .map(|number| folder(&format!("old{number}")))
            .collect::<Vec<_>>();
        projects.remember(many.iter().map(String::as_str));
        assert_eq!(projects.known().len(), 14);
        projects.remember([].into_iter());
        assert_eq!(projects.known().len(), FOLDERS_KEPT);
        fs::remove_dir_all(&work).unwrap();
    }
}
