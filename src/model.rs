//! Ce qui est réglé : les sources reliées, les émissions (qui est à table, sa caméra, son micro, ce qu'on enregistre et
//! ce qu'on diffuse), les formats. Un seul fichier, `studio.json`.
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Une source du Core reliée dans le Routage.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Input {
    pub id: String,
    pub source: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub role: String,
    /// Il mène l'émission.
    pub host: bool,
    /// À distance : son image et son son viennent de la même source.
    pub remote: bool,
    /// La caméra qui le cadre (une entrée ; vide : le plan large).
    pub cam: String,
    /// Son micro (une entrée ; vide : aucun), et son canal (0 : tous).
    pub mic: String,
    pub channel: u8,
}

impl Person {
    pub fn first(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or("")
    }
}

/// L'habillage : l'entrée où arrive l'image de Graphics, et son élément qui porte le nom de qui parle.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Dress {
    pub input: String,
    pub on: bool,
    pub names: bool,
    pub item: String,
}

/// Ce qui s'enregistre.
pub const RECORDS: [&str; 5] = ["pgm", "clean", "cams", "mics", "vertical"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Show {
    pub id: String,
    pub name: String,
    /// La dernière fois qu'elle a tourné (ms ; 0 : jamais).
    pub last: i64,
    pub people: Vec<Person>,
    /// Les caméras reliées dont elle ne se sert pas.
    pub off: Vec<String>,
    /// Le son de l'émission : les micros mélangés (vide), ou une entrée (la console).
    pub sound: String,
    /// `calm`, `normal`, `fast`.
    pub pace: String,
    pub manual: bool,
    pub record: Vec<String>,
    /// Les sorties réseau du Core lancées avec le tournage.
    pub send: Vec<String>,
    pub dress: Dress,
}

impl Default for Show {
    fn default() -> Show {
        Show {
            id: String::new(),
            name: String::new(),
            last: 0,
            people: vec![],
            off: vec![],
            sound: String::new(),
            pace: "normal".into(),
            manual: false,
            record: ["pgm", "cams", "mics"].map(String::from).to_vec(),
            send: vec![],
            dress: Dress::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub inputs: Vec<Input>,
    pub shows: Vec<Show>,
    /// L'émission ouverte.
    pub show: String,
    /// Les profils du Core : les vidéos, les micros (vide : le premier qui convient).
    pub video: String,
    pub audio: String,
}

impl Config {
    pub fn current(&self) -> Option<&Show> {
        self.shows.iter().find(|s| s.id == self.show)
    }

    pub fn current_mut(&mut self) -> Option<&mut Show> {
        let id = self.show.clone();
        self.shows.iter_mut().find(|s| s.id == id)
    }

    pub fn input(&self, id: &str) -> Option<&Input> {
        self.inputs.iter().find(|i| i.id == id)
    }
}

fn path(dir: &Path) -> std::path::PathBuf {
    dir.join("studio.json")
}

pub fn load(dir: &Path) -> Config {
    let p = path(dir);
    let Ok(t) = std::fs::read(&p) else { return Config::default() };
    serde_json::from_slice(&t).unwrap_or_else(|e| {
        // Gardé à côté : rien n'est écrasé.
        tracing::error!("ERROR {}: {e}", p.display());
        let _ = std::fs::rename(&p, dir.join("studio.json.bad"));
        Config::default()
    })
}

/// Écrit à côté puis renommé : jamais un fichier à moitié.
pub fn write<T: Serialize>(file: &Path, v: &T) -> std::io::Result<()> {
    let tmp = file.with_extension("new");
    let mut f = std::fs::File::create(&tmp)?;
    serde_json::to_writer_pretty(&mut f, v)?;
    f.sync_all()?;
    std::fs::rename(tmp, file)
}

pub fn save(dir: &Path, c: &Config) -> std::io::Result<()> {
    write(&path(dir), c)
}

/// Un nom tel qu'il est gardé.
pub fn clean(s: &str, most: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_and_read_back() {
        let d = std::env::temp_dir().join(format!("studio-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(load(&d), Config::default());
        let c =
            Config { show: "a".into(), shows: vec![Show { id: "a".into(), ..Show::default() }], ..Config::default() };
        save(&d, &c).unwrap();
        assert_eq!(load(&d), c);
        assert_eq!(load(&d).current().unwrap().pace, "normal");
        std::fs::write(path(&d), b"{").unwrap();
        assert_eq!(load(&d), Config::default());
        assert!(d.join("studio.json.bad").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn names() {
        assert_eq!(clean("  Claire \n Martin ", 40), "Claire Martin");
        assert_eq!(Person { name: "Claire Martin".into(), ..Person::default() }.first(), "Claire");
    }
}
