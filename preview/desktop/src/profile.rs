//! Application-owned settings only. Reads and writes never go through the document engine.
use crate::model::SavedSession;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Classic,
    #[default]
    Minimal,
}
#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TimeFormat {
    #[default]
    System,
    Twelve,
    TwentyFour,
}
#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Face {
    #[default]
    Sans,
    Round,
    Editorial,
    Handwritten,
    Poster,
    Mono,
    Pixel,
    Led,
}
impl Face {
    pub const ALL: [Face; 8] = [
        Face::Sans,
        Face::Round,
        Face::Editorial,
        Face::Handwritten,
        Face::Poster,
        Face::Mono,
        Face::Pixel,
        Face::Led,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Face::Sans => "System",
            Face::Round => "Round",
            Face::Editorial => "Editorial",
            Face::Handwritten => "Handwritten",
            Face::Poster => "Poster",
            Face::Mono => "Mono",
            Face::Pixel => "Pixel",
            Face::Led => "LED",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    pub compact: bool,
    pub face: Face,
    pub time_format: TimeFormat,
    pub weight: i32,
    pub width: i32,
    pub photo_name: Option<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Minimal,
            compact: true,
            face: Face::Sans,
            time_format: TimeFormat::System,
            weight: 500,
            width: 100,
            photo_name: None,
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct ProfileFile {
    pub version: u32,
    pub settings: Settings,
    pub sessions: Vec<SavedSession>,
}
#[derive(Clone)]
pub struct Profile(pub PathBuf);
impl Profile {
    pub fn default_location() -> Option<Self> {
        if let Some(custom) = std::env::var_os("KATAKAGE_PROFILE") {
            let p = PathBuf::from(custom);
            if p.is_absolute() {
                return Some(Self(p));
            }
        }
        #[cfg(target_os = "windows")]
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        #[cfg(target_os = "macos")]
        let base =
            std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
        base.filter(|p| p.is_absolute())
            .map(|p| Self(p.join("Katakage")))
    }
    pub fn ensure(&self) -> Result<(), String> {
        let mut b = fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&self.0)
            .map_err(|e| format!("Cannot open the local profile: {e}"))
    }
    pub fn read(&self) -> Result<Option<ProfileFile>, String> {
        let p = self.0.join("shell-v1.json");
        let f = match fs::File::open(&p) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        let mut raw = vec![];
        f.take(1_048_577)
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        if raw.len() > 1_048_576 {
            return Err("Saved profile is too large.".into());
        }
        let mut doc: ProfileFile =
            serde_json::from_slice(&raw).map_err(|_| "Saved profile is invalid.".to_owned())?;
        if doc.sessions.len() > 12 {
            return Err("Too many local fixture sessions.".into());
        }
        if doc.version != 1 {
            return Err("Unrecognized profile version.".into());
        }
        doc.settings.width = doc.settings.width.clamp(75, 125);
        doc.settings.weight = doc.settings.weight.clamp(300, 700);
        if let Some(n) = &doc.settings.photo_name {
            if n.chars().count() > 96 || n.contains(['/', '\\']) {
                doc.settings.photo_name = None
            }
        }
        Ok(Some(doc))
    }
    pub fn write(&self, file: &ProfileFile) -> Result<(), String> {
        self.ensure()?;
        let bytes = serde_json::to_vec(file).map_err(|e| e.to_string())?;
        if bytes.len() > 1_048_576 {
            return Err("Session is too large to save.".into());
        }
        atomic(&self.0.join("shell-v1.json"), &bytes)
    }
    pub fn photo(&self) -> PathBuf {
        self.0.join("wallpaper.jpg")
    }
    pub fn built_in(&self) -> Result<PathBuf, String> {
        let seed = self.0.join("fixture-v1");
        Self(seed.clone()).ensure()?;
        Self(seed.join("workbench/styles")).ensure()?;
        for (f, bytes) in [
            (
                "workbench/choices.html",
                include_bytes!("../../../fixtures/workbench/choices.html").as_slice(),
            ),
            (
                "workbench/index.html",
                include_bytes!("../../../fixtures/workbench/index.html").as_slice(),
            ),
            (
                "workbench/disclosure.html",
                include_bytes!("../../../fixtures/workbench/disclosure.html").as_slice(),
            ),
            (
                "workbench/cards.html",
                include_bytes!("../../../fixtures/workbench/cards.html").as_slice(),
            ),
            (
                "workbench/typography.html",
                include_bytes!("../../../fixtures/workbench/typography.html").as_slice(),
            ),
            (
                "workbench/gallery.html",
                include_bytes!("../../../fixtures/workbench/gallery.html").as_slice(),
            ),
            (
                "workbench/bench-icon.svg",
                include_bytes!("../../../fixtures/workbench/bench-icon.svg").as_slice(),
            ),
            (
                "workbench/gallery-icon.svg",
                include_bytes!("../../../fixtures/workbench/gallery-icon.svg").as_slice(),
            ),
            (
                "workbench/records.html",
                include_bytes!("../../../fixtures/workbench/records.html").as_slice(),
            ),
            (
                "workbench/codec-test.jpg",
                include_bytes!("../../../fixtures/workbench/codec-test.jpg").as_slice(),
            ),
            (
                "workbench/diagram.svg",
                include_bytes!("../../../fixtures/workbench/diagram.svg").as_slice(),
            ),
            (
                "workbench/alpha-pixels.png",
                include_bytes!("../../../fixtures/workbench/alpha-pixels.png").as_slice(),
            ),
            (
                "workbench/styles/base.css",
                include_bytes!("../../../fixtures/workbench/styles/base.css").as_slice(),
            ),
            (
                "index.html",
                include_bytes!("../../../fixtures/index.html").as_slice(),
            ),
            (
                "study.html",
                include_bytes!("../../../fixtures/study.html").as_slice(),
            ),
            (
                "lightwell.ppm",
                include_bytes!("../../../fixtures/lightwell.ppm").as_slice(),
            ),
        ] {
            let p = seed.join(f);
            if !p.exists() {
                atomic(&p, bytes)?
            }
        }
        Ok(seed.join("index.html"))
    }
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("Invalid settings directory")?;
    let mut f = tempfile::Builder::new()
        .prefix(".katakage-")
        .tempfile_in(dir)
        .map_err(|e| e.to_string())?;
    f.write_all(bytes)
        .and_then(|_| f.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    f.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;
    #[test]
    fn restart_preserves_tab_identity_not_just_label() {
        let d = tempfile::tempdir().unwrap();
        let p = Profile(d.path().join("profile"));
        let seed = p.built_in().unwrap();
        let mut b = Browser::new(&seed).unwrap();
        b.go("index.html", false).unwrap();
        let a = b.active().id;
        b.bookmark();
        b.other_container(1).unwrap();
        let other = b.active().id;
        b.new_workspace("Studio").unwrap();
        b.switch(0).unwrap();
        let settings = Settings {
            mode: Mode::Classic,
            compact: false,
            ..Default::default()
        };
        p.write(&ProfileFile {
            version: 1,
            settings,
            sessions: vec![b.snapshot()],
        })
        .unwrap();
        let f = p.read().unwrap().unwrap();
        assert_eq!(f.settings.mode, Mode::Classic);
        let mut n = Browser::new(&seed).unwrap();
        n.restore(f.sessions.into_iter().next().unwrap()).unwrap();
        assert_eq!(n.tabs.len(), 3);
        assert_eq!(n.active().id, other);
        assert_eq!(n.active().container, 1);
        n.select(a).unwrap();
        assert_eq!(n.active().container, 0);
        assert!(n.marked());
        assert!(n.mount().unwrap().is_some());
    }
    #[test]
    fn rejected_future_profile_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let p = Profile(d.path().into());
        let raw = br#"{"version":22,"settings":{},"sessions":[]}"#;
        atomic(&p.0.join("shell-v1.json"), raw).unwrap();
        assert!(p.read().is_err());
        assert_eq!(fs::read(p.0.join("shell-v1.json")).unwrap(), raw);
    }
}
