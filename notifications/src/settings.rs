use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::time::SystemTime;
use std::{env, fs, io, process};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    TopStart,
    Top,
    TopEnd,
    BottomStart,
    Bottom,
    #[default]
    BottomEnd,
}

impl Place {
    pub fn above(self) -> bool {
        matches!(self, Self::TopStart | Self::Top | Self::TopEnd)
    }

    pub(crate) fn nearest(above: bool, across: f32) -> Self {
        match (above, across) {
            (true, ..0.33) => Self::TopStart,
            (true, ..=0.67) => Self::Top,
            (true, _) => Self::TopEnd,
            (false, ..0.33) => Self::BottomStart,
            (false, ..=0.67) => Self::Bottom,
            (false, _) => Self::BottomEnd,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub place: Place,
    pub across: f32,
    pub down: f32,
    pub screen: String,
    pub seconds: u64,
    pub games: bool,
    #[serde(flatten)]
    newer: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        let edge = 16.0;
        Self {
            place: Place::default(),
            across: edge,
            down: edge,
            screen: String::new(),
            seconds: 4,
            games: true,
            newer: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Change {
    pub place: Option<Place>,
    pub seconds: Option<u64>,
    pub games: Option<bool>,
}

fn file() -> Option<PathBuf> {
    env::var_os("GRAPHITE_DATA")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Graphite")))
        .map(|folder| folder.join("notifications.json"))
}

impl Settings {
    pub fn saved() -> bool {
        file().is_some_and(|file| file.is_file())
    }

    pub fn load() -> Self {
        file()
            .and_then(|file| fs::read(file).ok())
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let file = file().ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
        let fresh = file.with_extension(format!("{}.tmp", process::id()));
        fs::create_dir_all(file.with_file_name(""))?;
        fs::write(&fresh, serde_json::to_vec_pretty(self)?)?;
        fs::rename(fresh, file)
    }

    pub fn change(change: impl FnOnce(&mut Self)) -> io::Result<()> {
        let mut settings = Self::load();
        change(&mut settings);
        settings.save()
    }

    pub fn apply(&mut self, change: Change) {
        if let Some(place) = change.place {
            self.move_to(place);
        }
        self.seconds = change.seconds.unwrap_or(self.seconds);
        self.games = change.games.unwrap_or(self.games);
    }

    pub fn move_to(&mut self, place: Place) {
        let Self { across, down, .. } = Self::default();
        self.across = if matches!(place, Place::Top | Place::Bottom) {
            0.0
        } else {
            across
        };
        (self.place, self.down) = (place, down);
    }
}

#[derive(Default)]
pub(crate) struct Watched {
    written: Option<SystemTime>,
    pub settings: Settings,
}

impl Watched {
    pub fn look(&mut self) -> bool {
        let written = file()
            .and_then(|file| fs::metadata(file).ok())
            .and_then(|about| about.modified().ok());
        let changed = written != self.written;
        if changed {
            self.written = written;
            self.settings = Settings::load();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slates_old_settings_are_read_as_they_are_and_unknown_ones_survive() {
        let old = r#"{"place":"top-end","across":16.0,"down":73.0,"screen":"\\\\?\\DISPLAY#A","seconds":2,"games":true,"sound":"soft"}"#;
        let settings = serde_json::from_str::<Settings>(old).unwrap();
        assert_eq!(
            (settings.place, settings.down, settings.seconds),
            (Place::TopEnd, 73.0, 2)
        );
        assert_eq!(
            serde_json::to_value(&settings).unwrap(),
            serde_json::from_str::<Value>(old).unwrap()
        );
        assert_eq!(
            serde_json::from_str::<Settings>("{}").unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn choosing_a_place_goes_back_to_its_edge() {
        let mut settings = Settings {
            across: 300.0,
            down: 90.0,
            ..Settings::default()
        };
        settings.move_to(Place::Top);
        assert_eq!((settings.across, settings.down), (0.0, 16.0));
        settings.move_to(Place::TopEnd);
        assert_eq!(
            (settings.place, settings.across, settings.down),
            (Place::TopEnd, 16.0, 16.0)
        );
    }

    #[test]
    fn a_change_touches_only_what_it_names() {
        let dragged = Settings {
            across: 300.0,
            down: 90.0,
            ..Settings::default()
        };
        let mut settings = dragged.clone();
        settings.apply(serde_json::from_str(r#"{"seconds":9,"later":1}"#).unwrap());
        assert_eq!(
            settings,
            Settings {
                seconds: 9,
                ..dragged
            }
        );
        settings.apply(serde_json::from_str(r#"{"place":"top","games":false}"#).unwrap());
        assert_eq!(
            settings,
            Settings {
                place: Place::Top,
                across: 0.0,
                seconds: 9,
                games: false,
                ..Settings::default()
            }
        );
    }
}
