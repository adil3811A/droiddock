//! Settings and known phones, kept in one small file on this computer.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Context, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Light or dark, whichever the computer uses.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FrameRate {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "30")]
    Thirty,
    #[serde(rename = "60")]
    Sixty,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub frame_rate: FrameRate,
    /// Another folder with the Android tools, if not the usual one.
    pub tools_folder: Option<PathBuf>,
    /// Whether the user saw which Android tools were here already.
    pub tools_seen: bool,
    /// Places set before, newest first, as "latitude, longitude".
    pub recent_places: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub position: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnownPhone {
    /// The maker's serial number.
    pub id: String,
    pub name: String,
    /// True once the user gave it a name of their own.
    pub renamed: bool,
    pub android: String,
    /// Its name on the Wi-Fi, known after pairing.
    pub wireless_name: Option<String>,
    /// Set from DroidDock, and not given back yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub location_set: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub settings: Settings,
    pub phones: Vec<KnownPhone>,
}

#[derive(Debug)]
pub struct Store {
    file: PathBuf,
    pub saved: Saved,
}

const PLACES: usize = 5;

impl Store {
    pub fn open(dir: &Path) -> Self {
        let file = dir.join("droiddock.json");
        let saved = match fs::read(&file) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_else(|_| {
                // Keep the unreadable file, in case somebody can repair it.
                fs::rename(&file, dir.join("droiddock.damaged.json")).ok();
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        Store { file, saved }
    }

    pub fn save(&self) -> Result<()> {
        const UNSAVED: &str = "The settings could not be saved";
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).context(UNSAVED)?;
        }
        let text = serde_json::to_vec_pretty(&self.saved).context(UNSAVED)?;
        let temp = self.file.with_extension("json.new");
        fs::write(&temp, text).and_then(|_| fs::rename(&temp, &self.file)).context(UNSAVED)
    }

    /// Notes a phone that is connected now. A name the user chose stays.
    pub fn remember(&mut self, id: &str, name: &str, android: &str) -> Result<()> {
        let before = self.saved.phones.clone();
        match self.saved.phones.iter_mut().find(|p| p.id == id) {
            Some(phone) => {
                if !phone.renamed {
                    phone.name = name.into();
                }
                phone.android = android.into();
            }
            None => self.saved.phones.push(KnownPhone {
                id: id.into(),
                name: name.into(),
                android: android.into(),
                ..KnownPhone::default()
            }),
        }
        if self.saved.phones == before {
            return Ok(());
        }
        self.save()
    }

    pub fn phone(&mut self, id: &str) -> Result<&mut KnownPhone> {
        self.saved.phones.iter_mut().find(|p| p.id == id).context("That phone is no longer in the list")
    }

    pub fn add_place(&mut self, place: Place) -> Result<()> {
        let places = &mut self.saved.settings.recent_places;
        // A place set again by its numbers keeps the name it had.
        let known = places.iter().find(|p| p.position == place.position).cloned();
        places.retain(|p| p.position != place.position);
        places.insert(0, known.filter(|_| place.name.is_empty()).unwrap_or(place));
        places.truncate(PLACES);
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_phones_between_starts() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path());
        store.remember("R1", "Galaxy", "14").unwrap();
        let phone = store.phone("R1").unwrap();
        phone.name = "Office phone".into();
        phone.renamed = true;
        store.save().unwrap();
        let mut again = Store::open(dir.path());
        again.remember("R1", "Galaxy", "15").unwrap();
        assert_eq!(
            (again.saved.phones[0].name.as_str(), again.saved.phones[0].android.as_str()),
            ("Office phone", "15")
        );
        assert_eq!(again.saved.phones.len(), 1);
    }

    #[test]
    fn survives_a_damaged_or_older_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("droiddock.json"), "{ not json").unwrap();
        assert_eq!(Store::open(dir.path()).saved, Saved::default());
        assert!(dir.path().join("droiddock.damaged.json").exists());
        fs::write(dir.path().join("droiddock.json"), r#"{"settings":{"theme":"dark"}}"#).unwrap();
        assert_eq!(Store::open(dir.path()).saved.settings.theme, Theme::Dark);
    }

    #[test]
    fn keeps_a_short_list_of_places() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path());
        for i in 0..8 {
            store.add_place(Place { name: format!("P{i}"), position: format!("{i}, {i}") }).unwrap();
        }
        store.add_place(Place { name: String::new(), position: "5, 5".into() }).unwrap();
        let names: Vec<&str> = store.saved.settings.recent_places.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["P5", "P7", "P6", "P4", "P3"]);
    }
}
