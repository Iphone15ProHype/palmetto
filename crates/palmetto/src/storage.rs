use alloc::string::{String, ToString};
use alloc::vec::Vec;

use palmetto_rt::config::{self, Config, SECTION_KEYS, SECTION_MOD};
use palmetto_rt::math::Vec3;

use crate::{Error, Game, Result};

pub const SETTINGS_FILE: &str = "settings.toml";
pub const STORE_FILE: &str = "store.txt";
const STORE_HEADER: &str = "# Palmetto store 1";
pub const STORE_SAVE_DELAY_MS: u64 = 1000;
pub const MAX_FILE: usize = 16 << 20;

#[derive(Default)]
pub(crate) struct Storage {
    pub(crate) package: String,
    pub(crate) merged: Config,
    pub(crate) saved: Config,
    store: Option<StoreData>,
    store_dirty_at: Option<u64>,
}

impl Storage {
    pub(crate) fn new(package: &str, merged: Config, saved: Config) -> Self {
        Self {
            package: package.to_string(),
            merged,
            saved,
            store: None,
            store_dirty_at: None,
        }
    }

    pub(crate) fn service(&mut self, now: u64) {
        if self.store_dirty_at.is_some_and(|t| now.saturating_sub(t) >= STORE_SAVE_DELAY_MS) {
            if let Err(e) = self.save_store() {
                crate::log!("store: {e}");
            }
            self.store_dirty_at = None;
        }
    }

    fn store(&mut self) -> &mut StoreData {
        if self.store.is_none() {
            let text = read(&self.package, STORE_FILE).map(|b| String::from_utf8_lossy(&b).into_owned());
            let (data, bad) = StoreData::parse(text.as_deref().unwrap_or(""));
            if bad > 0 {
                crate::log!("store: {bad} unreadable line(s) in {STORE_FILE} ignored");
            }
            self.store = Some(data);
        }
        self.store.as_mut().unwrap_or_else(|| unreachable!())
    }

    fn save_store(&mut self) -> Result<()> {
        let text = self.store().to_text();
        write(&self.package, STORE_FILE, text.as_bytes())
    }
}

pub(crate) fn clean_path(rel: &str) -> Result<String> {
    let bad = Error::InvalidArgument("a path inside the mod's folder (no `..`, drive or leading slash)");
    if rel.is_empty() || rel.len() > 200 || rel.starts_with(['/', '\\']) {
        return Err(bad);
    }
    let mut out = String::new();
    for part in rel.split(['/', '\\']) {
        let forbidden = |c: char| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|');
        if part.is_empty() || part == "." || part == ".." || part.chars().any(forbidden) || part.ends_with(['.', ' ']) {
            return Err(bad);
        }
        if !out.is_empty() {
            out.push('\\');
        }
        out.push_str(part);
    }
    Ok(out)
}

#[cfg(not(test))]
fn full_path(package: &str, rel: &str) -> palmetto_rt::sys::WidePath {
    let dir = palmetto_rt::sys::exe_dir();
    palmetto_rt::sys::WidePath::join(&[&dir], &alloc::format!("mods\\{package}\\{rel}"))
}

#[cfg(not(test))]
fn read(package: &str, rel: &str) -> Option<Vec<u8>> {
    palmetto_rt::sys::read_file(&full_path(package, rel), MAX_FILE)
}

#[cfg(test)]
fn read(_: &str, _: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(not(test))]
fn write(package: &str, rel: &str, data: &[u8]) -> Result<()> {
    use palmetto_rt::sys;
    let dir = sys::exe_dir();
    let mut sub = alloc::format!("mods\\{package}");
    let mut folders_ok = sys::create_dir(&sys::WidePath::join(&[&dir], &sub));
    if let Some((folders, _)) = rel.rsplit_once('\\') {
        for f in folders.split('\\') {
            sub.push('\\');
            sub.push_str(f);
            folders_ok &= sys::create_dir(&sys::WidePath::join(&[&dir], &sub));
        }
    }
    if sys::write_file_atomic(&full_path(package, rel), data) {
        Ok(())
    } else if !folders_ok {
        Err(Error::Io("can't create the mod's folder"))
    } else {
        Err(Error::Io("can't write the file"))
    }
}

#[cfg(not(test))]
fn delete(package: &str, rel: &str) -> bool {
    palmetto_rt::sys::delete_file(&full_path(package, rel))
}

#[cfg(not(test))]
fn list(package: &str, rel: &str) -> Vec<palmetto_rt::sys::DirEntry> {
    palmetto_rt::sys::list_dir(&full_path(package, rel)).unwrap_or_default()
}

#[cfg(test)]
fn write(_: &str, _: &str, _: &[u8]) -> Result<()> {
    Err(Error::Io("no files in host tests"))
}
#[cfg(test)]
fn delete(_: &str, _: &str) -> bool {
    false
}
#[cfg(test)]
fn list(_: &str, _: &str) -> Vec<palmetto_rt::sys::DirEntry> {
    Vec::new()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StoreData {
    entries: Vec<(String, String)>,
}

fn escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
}

fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match it.next()? {
            '\\' => '\\',
            't' => '\t',
            'n' => '\n',
            'r' => '\r',
            _ => return None,
        });
    }
    Some(out)
}

impl StoreData {
    pub(crate) fn parse(text: &str) -> (Self, usize) {
        let mut d = Self::default();
        let mut bad = 0;
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match line.split_once('\t').and_then(|(k, v)| Some((unescape(k)?, unescape(v)?))) {
                Some((k, v)) if !k.is_empty() => d.set(&k, &v),
                _ => bad += 1,
            }
        }
        (d, bad)
    }

    pub(crate) fn to_text(&self) -> String {
        let mut out = String::from(STORE_HEADER);
        out.push('\n');
        for (k, v) in &self.entries {
            escape(&mut out, k);
            out.push('\t');
            escape(&mut out, v);
            out.push('\n');
        }
        out
    }

    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) {
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = value.to_string(),
            None => self.entries.push((key.to_string(), value.to_string())),
        }
    }

    pub(crate) fn remove(&mut self, key: &str) -> bool {
        let n = self.entries.len();
        self.entries.retain(|(k, _)| k != key);
        n != self.entries.len()
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
}

pub fn format_vec3(v: Vec3) -> String {
    alloc::format!("{},{},{}", v.x, v.y, v.z)
}

pub fn parse_vec3(s: &str) -> Option<Vec3> {
    let mut it = s.split(',').map(|p| p.trim().parse::<f32>().ok());
    let v = Vec3::new(it.next()??, it.next()??, it.next()??);
    (it.next().is_none() && v.x.is_finite() && v.y.is_finite() && v.z.is_finite()).then_some(v)
}

pub struct Settings<'g> {
    g: &'g Game<'g>,
}

fn mod_key(key: &str) -> Result<String> {
    let ok = !key.is_empty()
        && key.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    if ok {
        Ok(alloc::format!("{SECTION_MOD}.{}", key.to_ascii_lowercase()))
    } else {
        Err(Error::InvalidArgument("a setting key (letters, digits, `_`, `-`, dots between sections)"))
    }
}

impl Settings<'_> {
    pub fn get(&self, key: &str) -> Option<String> {
        let k = mod_key(key).ok()?;
        self.g.state.borrow().storage.merged.get(&k).map(String::from)
    }

    pub fn get_u64(&self, key: &str) -> Option<u64> {
        config::parse_u64(&self.get(key)?)
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key)?.trim().parse().ok()
    }

    pub fn get_f32(&self, key: &str) -> Option<f32> {
        self.get(key)?.trim().parse().ok().filter(|f: &f32| f.is_finite())
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        config::parse_bool(&self.get(key)?)
    }

    pub fn get_vec3(&self, key: &str) -> Option<Vec3> {
        parse_vec3(&self.get(key)?)
    }

    pub fn set(&self, key: &str, value: impl core::fmt::Display) -> Result<()> {
        let k = mod_key(key)?;
        let v = value.to_string();
        let mut s = self.g.state.borrow_mut();
        s.storage.saved.remove(&k);
        s.storage.saved.set(&k, &v);
        s.storage.merged.set(&k, &v);
        Ok(())
    }

    pub fn set_vec3(&self, key: &str, v: Vec3) -> Result<()> {
        self.set(key, format_vec3(v))
    }

    pub fn remove(&self, key: &str) -> Result<bool> {
        let k = mod_key(key)?;
        let mut s = self.g.state.borrow_mut();
        let had = s.storage.saved.remove(&k);
        if had {
            let saved = s.storage.saved.clone();
            s.storage.merged.remove(&k);
            s.storage.merged.merge(saved);
        }
        Ok(had)
    }

    pub fn keys(&self, section: &str) -> Vec<(String, String)> {
        let name = if section.is_empty() { SECTION_MOD.to_string() } else { alloc::format!("{SECTION_MOD}.{}", section.to_ascii_lowercase()) };
        let s = self.g.state.borrow();
        s.storage.merged.keys(&name).into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    pub fn sections(&self) -> Vec<String> {
        let s = self.g.state.borrow();
        s.storage
            .merged
            .sections()
            .into_iter()
            .filter_map(|sec| sec.strip_prefix(SECTION_MOD).and_then(|r| r.strip_prefix('.')))
            .map(String::from)
            .collect()
    }

    pub fn save(&self) -> Result<()> {
        let (package, text) = {
            let s = self.g.state.borrow();
            (s.storage.package.clone(), s.storage.saved.to_toml())
        };
        let header = "# Saved by the mod; read on the next start on top of the other settings. Edit freely.\n";
        write(&package, SETTINGS_FILE, alloc::format!("{header}{text}").as_bytes())
    }
}

pub(crate) fn load_saved(package: &str) -> (Config, Vec<String>) {
    let Some(bytes) = read(package, SETTINGS_FILE) else { return (Config::default(), Vec::new()) };
    let (c, p) = Config::parse(&String::from_utf8_lossy(&bytes));
    let mut bad: Vec<String> = p.iter().map(|p| alloc::format!("{SETTINGS_FILE} {p}")).collect();
    let mut kept = Config::default();
    for sec in c.sections() {
        let ours = sec == SECTION_KEYS || sec == SECTION_MOD || sec.starts_with("mod.");
        if !ours {
            bad.push(alloc::format!("{SETTINGS_FILE}: section `[{sec}]` ignored (only [mod...] and [keys] are read there)"));
            continue;
        }
        for (k, v) in c.keys(sec) {
            kept.set(&alloc::format!("{sec}.{k}"), v);
        }
    }
    (kept, bad)
}

pub struct Store<'g> {
    g: &'g Game<'g>,
}

impl Store<'_> {
    fn with<R>(&self, f: impl FnOnce(&mut StoreData) -> R) -> R {
        let mut s = self.g.state.borrow_mut();
        f(s.storage.store())
    }

    fn changed(&self) {
        self.g.state.borrow_mut().storage.store_dirty_at = Some(self.g.now);
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.with(|d| d.get(key).map(String::from))
    }
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key)?.trim().parse().ok()
    }
    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key)?.trim().parse().ok().filter(|f: &f64| f.is_finite())
    }
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        config::parse_bool(&self.get(key)?)
    }
    pub fn get_vec3(&self, key: &str) -> Option<Vec3> {
        parse_vec3(&self.get(key)?)
    }

    pub fn set(&self, key: &str, value: impl core::fmt::Display) -> Result<()> {
        if key.is_empty() {
            return Err(Error::InvalidArgument("an empty store key"));
        }
        let v = value.to_string();
        self.with(|d| d.set(key, &v));
        self.changed();
        Ok(())
    }
    pub fn set_vec3(&self, key: &str, v: Vec3) -> Result<()> {
        self.set(key, format_vec3(v))
    }

    pub fn remove(&self, key: &str) -> bool {
        let had = self.with(|d| d.remove(key));
        if had {
            self.changed();
        }
        had
    }

    pub fn keys(&self) -> Vec<String> {
        self.with(|d| d.keys().map(String::from).collect())
    }

    pub fn with_prefix(&self, prefix: &str) -> Vec<(String, String)> {
        self.with(|d| {
            d.entries
                .iter()
                .filter_map(|(k, v)| Some((k.strip_prefix(prefix)?.to_string(), v.clone())))
                .collect()
        })
    }

    pub fn save(&self) -> Result<()> {
        let r = self.g.state.borrow_mut().storage.save_store();
        if r.is_ok() {
            self.g.state.borrow_mut().storage.store_dirty_at = None;
        }
        r
    }
}

impl<'r> Game<'r> {
    pub fn settings(&self) -> Settings<'_> {
        Settings { g: self }
    }

    pub fn store(&self) -> Store<'_> {
        Store { g: self }
    }

    pub fn read_mod_file(&self, path: &str) -> Result<Vec<u8>> {
        let rel = clean_path(path)?;
        let package = self.state.borrow().storage.package.clone();
        read(&package, &rel).ok_or(Error::NotFound)
    }

    pub fn read_mod_text(&self, path: &str) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.read_mod_file(path)?).into_owned())
    }

    pub fn write_mod_file(&self, path: &str, data: &[u8]) -> Result<()> {
        let rel = clean_path(path)?;
        let package = self.state.borrow().storage.package.clone();
        write(&package, &rel, data)
    }

    pub fn delete_mod_file(&self, path: &str) -> Result<bool> {
        let rel = clean_path(path)?;
        let package = self.state.borrow().storage.package.clone();
        Ok(delete(&package, &rel))
    }

    pub fn mod_files(&self, dir: &str) -> Result<Vec<palmetto_rt::sys::DirEntry>> {
        let rel = if dir.is_empty() { String::new() } else { clean_path(dir)? };
        let package = self.state.borrow().storage.package.clone();
        Ok(list(&package, &rel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_in_the_folder() {
        assert_eq!(clean_path("a.txt").unwrap(), "a.txt");
        assert_eq!(clean_path("data/sub\\b.bin").unwrap(), "data\\sub\\b.bin");
        for bad in ["", "/a", "\\a", "../a", "a/../b", "c:/x", "a//b", "a/./b", "x?", "trail.", "nul\0"] {
            assert!(clean_path(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn store_round_trips() {
        let mut d = StoreData::default();
        d.set("teleport.home", "1.5,2,3");
        d.set("note", "tab\there\nnew \\ line");
        d.set("teleport.home", "4,5,6");
        let text = d.to_text();
        assert!(text.starts_with(STORE_HEADER));
        let (e, bad) = StoreData::parse(&text);
        assert_eq!(bad, 0);
        assert_eq!(d, e);
        assert_eq!(e.get("teleport.home"), Some("4,5,6"));
        assert_eq!(e.keys().collect::<Vec<_>>(), vec!["teleport.home", "note"]);
        let (f, bad) = StoreData::parse("# x\nno tab here\nk\tbad \\q escape\nok\tv\r\n");
        assert_eq!(bad, 2);
        assert_eq!(f.get("ok"), Some("v"));
    }

    #[test]
    fn positions() {
        let v = Vec3::new(1.5, -2.0, 30.25);
        assert_eq!(parse_vec3(&format_vec3(v)), Some(v));
        assert_eq!(parse_vec3(" 1 , 2 , 3 "), Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(parse_vec3("1,2"), None);
        assert_eq!(parse_vec3("1,2,3,4"), None);
        assert_eq!(parse_vec3("1,nan,3"), None);
    }

    #[test]
    fn setting_keys() {
        assert_eq!(mod_key("Speed").unwrap(), "mod.speed");
        assert_eq!(mod_key("ui.color").unwrap(), "mod.ui.color");
        assert!(mod_key("").is_err());
        assert!(mod_key("a..b").is_err());
        assert!(mod_key("a b").is_err());
    }
}
