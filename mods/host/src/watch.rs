use crate::queue::locked;
use notify::{Config, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Changes {
    pub all: bool,
    pub places: BTreeSet<PathBuf>,
}

impl Changes {
    pub fn touch(&self, place: &Path) -> bool {
        self.all || self.places.contains(place)
    }
}

#[derive(Default)]
struct Shared {
    followed: BTreeSet<(PathBuf, bool)>,
    changes: Changes,
}

pub struct Watch {
    watcher: RecommendedWatcher,
    shared: Arc<Mutex<Shared>>,
}

fn nearest(followed: &BTreeSet<(PathBuf, bool)>, path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|place| {
            [false, true]
                .iter()
                .any(|&deep| followed.contains(&((*place).to_owned(), deep)))
        })
        .map(Path::to_owned)
}

impl Watch {
    pub fn new(told: impl Fn() + Send + 'static) -> notify::Result<Self> {
        let shared = Arc::<Mutex<Shared>>::default();
        let hearing = shared.clone();
        let watcher = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                let mut shared = locked(&hearing);
                let before = shared.changes.all || !shared.changes.places.is_empty();
                match event {
                    Ok(event) if !event.need_rescan() => {
                        for path in &event.paths {
                            let place = nearest(&shared.followed, path);
                            shared.changes.places.extend(place);
                        }
                    }
                    _ => shared.changes.all = true,
                }
                let now = shared.changes.all || !shared.changes.places.is_empty();
                drop(shared);
                if now && !before {
                    told();
                }
            },
            Config::default().with_event_kinds(EventKindMask::CORE),
        )?;
        Ok(Self { watcher, shared })
    }

    pub fn changes(&self) -> Changes {
        std::mem::take(&mut locked(&self.shared).changes)
    }

    pub fn follow(&mut self, wanted: BTreeSet<(PathBuf, bool)>, changes: &Changes) -> Vec<String> {
        let before = locked(&self.shared).followed.clone();
        let stays = |one: &(PathBuf, bool)| !(one.1 && changes.touch(&one.0));
        for (place, _) in before
            .iter()
            .filter(|one| !wanted.contains(one) || !stays(one))
        {
            let _ = self.watcher.unwatch(place);
        }
        locked(&self.shared).followed.clone_from(&wanted);
        let mut problems = Vec::new();
        for (place, deep) in wanted
            .iter()
            .filter(|one| !before.contains(one) || !stays(one))
        {
            let mode = if *deep {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            if let Err(error) = self.watcher.watch(place, mode)
                && place.is_dir()
            {
                problems.push(format!("Could not watch {}: {error}", place.display()));
            }
        }
        problems
    }
}
