use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use palmetto_rt::config::{self, Config, SECTION_KEYS, SECTION_MOD};
use palmetto_rt::keys::{parse_binding, Chord, Hotkeys};

use crate::menu::MenuHandler;
use crate::{Game, Result};

pub(crate) type ActionFn = Box<dyn FnMut(&Game<'_>) -> Result<()>>;

pub(crate) struct Action {
    pub(crate) name: String,
    pub(crate) default: Option<Chord>,
    pub(crate) run: ActionFn,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModInfo {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub url: String,
}

pub(crate) type StartFn = Box<dyn FnMut(&Game<'_>) -> Result<()>>;

pub struct Mod {
    pub(crate) info: ModInfo,
    pub(crate) on_start: Vec<StartFn>,
    pub(crate) on_unload: Vec<StartFn>,
    pub(crate) actions: Vec<Action>,
    pub(crate) menu: Option<(usize, Box<dyn MenuHandler>)>,
    config: Config,
    pub(crate) problems: Vec<String>,
    pub(crate) handlers: crate::events::Handlers,
    pub(crate) exports: Vec<crate::events::Export>,
    pub(crate) zones: Vec<(String, crate::events::Zone)>,
}

impl Mod {
    pub(crate) fn new(config: Config) -> Self {
        Self {
            info: ModInfo::default(),
            on_start: Vec::new(),
            on_unload: Vec::new(),
            actions: Vec::new(),
            menu: None,
            config,
            problems: Vec::new(),
            handlers: Default::default(),
            exports: Vec::new(),
            zones: Vec::new(),
        }
    }

    pub fn action<F>(&mut self, name: &str, key: impl Into<Chord>, run: F) -> &mut Self
    where
        F: FnMut(&Game<'_>) -> Result<()> + 'static,
    {
        self.add(name, Some(key.into()), Box::new(run))
    }

    pub fn menu(&mut self, key: impl Into<Chord>, handler: impl MenuHandler + 'static) -> &mut Self {
        if self.menu.is_some() {
            self.problems.push("a second menu was registered; keeping the first".to_string());
            return self;
        }
        let before = self.actions.len();
        self.add("menu", Some(key.into()), Box::new(|_| Ok(())));
        if self.actions.len() > before {
            self.menu = Some((before, Box::new(handler)));
        }
        self
    }

    pub fn unbound_action<F>(&mut self, name: &str, run: F) -> &mut Self
    where
        F: FnMut(&Game<'_>) -> Result<()> + 'static,
    {
        self.add(name, None, Box::new(run))
    }

    fn add(&mut self, name: &str, default: Option<Chord>, run: ActionFn) -> &mut Self {
        let valid = !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if !valid {
            self.problems.push(alloc::format!(
                "action name `{name}` is not lower-case letters, digits and `_`; not registered"
            ));
        } else if self.actions.iter().any(|a| a.name == name) {
            self.problems
                .push(alloc::format!("action `{name}` registered twice; keeping the first"));
        } else {
            self.actions.push(Action {
                name: name.to_string(),
                default,
                run,
            });
        }
        self
    }

    pub fn author(&mut self, author: &str) -> &mut Self {
        self.info.author = author.to_string();
        self
    }

    pub fn description(&mut self, text: &str) -> &mut Self {
        self.info.description = text.to_string();
        self
    }

    pub fn url(&mut self, url: &str) -> &mut Self {
        self.info.url = url.to_string();
        self
    }

    pub fn on_start<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>) -> Result<()> + 'static,
    {
        self.on_start.push(Box::new(f));
        self
    }

    pub fn on_unload<F>(&mut self, f: F) -> &mut Self
    where
        F: FnMut(&Game<'_>) -> Result<()> + 'static,
    {
        self.on_unload.push(Box::new(f));
        self
    }

    pub fn setting(&self, key: &str) -> Option<&str> {
        self.config.get(&alloc::format!("{SECTION_MOD}.{key}"))
    }

    pub fn setting_u64(&mut self, key: &str) -> Option<u64> {
        let v = self.setting(key)?;
        match config::parse_u64(v) {
            Some(n) => Some(n),
            None => {
                let v = v.to_string();
                self.problems.push(alloc::format!("`mod.{key}` = {v} is not a number; ignored"));
                None
            }
        }
    }

    pub fn setting_bool(&mut self, key: &str) -> Option<bool> {
        let v = self.setting(key)?;
        match config::parse_bool(v) {
            Some(b) => Some(b),
            None => {
                let v = v.to_string();
                self.problems.push(alloc::format!("`mod.{key}` = {v} is not true/false; ignored"));
                None
            }
        }
    }

    pub(crate) fn bindings(&self, strict: bool) -> (Hotkeys, Vec<String>) {
        let mut hk = Hotkeys::new();
        let mut bad = Vec::new();
        let overrides = self.config.section(SECTION_KEYS);
        for a in &self.actions {
            let chord = match overrides.iter().find(|(k, _)| *k == a.name) {
                Some((_, v)) => match parse_binding(v) {
                    Ok(c) => c,
                    Err(e) => {
                        bad.push(alloc::format!("`keys.{}` = {v}: {e}; keeping the default", a.name));
                        a.default
                    }
                },
                None => a.default,
            };
            hk.add(chord);
        }
        for (k, _) in overrides.iter().filter(|_| strict) {
            if !self.actions.iter().any(|a| a.name == *k) {
                bad.push(alloc::format!("`keys.{k}`: no action has that name"));
            }
        }
        for (i, j) in hk.conflicts() {
            bad.push(alloc::format!(
                "`{}` and `{}` share a hotkey; both will run",
                self.actions[i].name,
                self.actions[j].name
            ));
        }
        (hk, bad)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palmetto_rt::keys::{Key, KeyState};

    fn with_config(text: &str) -> Mod {
        let (c, p) = Config::parse(text);
        assert!(p.is_empty(), "{p:?}");
        Mod::new(c)
    }

    struct Down(&'static [Key]);
    impl KeyState for Down {
        fn is_down(&self, k: Key) -> bool {
            self.0.contains(&k)
        }
    }

    #[test]
    fn defaults_and_overrides() {
        let mut m = with_config("[keys]\nspawn = \"Ctrl+F5\"\nclear = none\n");
        m.action("spawn", Key::F5, |_| Ok(()))
            .action("give", Key::F6, |_| Ok(()))
            .action("clear", Key::F7, |_| Ok(()));
        m.unbound_action("extra", |_| Ok(()));
        let (mut hk, bad) = m.bindings(true);
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(hk.binding(0), Some(Chord::new(Key::F5).ctrl()));
        assert_eq!(hk.binding(1), Some(Chord::new(Key::F6)));
        assert_eq!(hk.binding(2), None);
        assert_eq!(hk.binding(3), None);
        assert_eq!(hk.poll(&Down(&[Key::F5])), Vec::<usize>::new(), "plain F5 no longer bound");
        assert_eq!(hk.poll(&Down(&[Key::Ctrl, Key::F5, Key::F6])), vec![0]);
    }

    #[test]
    fn bad_overrides_are_reported() {
        let mut m = with_config("keys.spawn = F99\nkeys.nope = F1\nkeys.give = F5\n");
        m.action("spawn", Key::F5, |_| Ok(())).action("give", Key::F6, |_| Ok(()));
        let (hk, bad) = m.bindings(true);
        assert_eq!(hk.binding(0), Some(Key::F5.into()), "default kept");
        assert_eq!(bad.len(), 3, "{bad:?}");
        assert!(bad[0].contains("keys.spawn") && bad[1].contains("keys.nope") && bad[2].contains("share a hotkey"));
    }

    #[test]
    fn other_mods_keys_are_not_complaints() {
        let mut m = with_config("keys.spawn = F99\nkeys.other_mods_action = F1\n");
        m.action("spawn", Key::F5, |_| Ok(()));
        let (_, bad) = m.bindings(false);
        assert_eq!(bad.len(), 1, "only the bad key: {bad:?}");
        assert!(bad[0].contains("keys.spawn"));
    }

    #[test]
    fn names_are_checked() {
        let mut m = with_config("");
        m.action("Spawn Car", Key::F5, |_| Ok(()))
            .action("ok_1", Key::F6, |_| Ok(()))
            .action("ok_1", Key::F7, |_| Ok(()));
        assert_eq!(m.actions.len(), 1);
        assert_eq!(m.problems.len(), 2);
    }

    #[test]
    fn metadata_and_start_hooks() {
        let mut m = with_config("");
        m.author("someone").description("does things").url("https://example.org").on_start(|_| Ok(())).on_unload(|_| Ok(()));
        assert_eq!(m.info.author, "someone");
        assert_eq!(m.info.description, "does things");
        assert_eq!(m.info.url, "https://example.org");
        assert_eq!(m.on_start.len(), 1);
        assert_eq!(m.on_unload.len(), 1);
        assert!(m.problems.is_empty());
    }

    #[test]
    fn mod_settings() {
        let mut m = with_config("[mod]\nvehicle = 0x10\nflag = yes\nbroken = zz\n");
        assert_eq!(m.setting("vehicle"), Some("0x10"));
        assert_eq!(m.setting_u64("vehicle"), Some(16));
        assert_eq!(m.setting_bool("flag"), Some(true));
        assert_eq!(m.setting_u64("broken"), None);
        assert_eq!(m.setting("missing"), None);
        assert_eq!(m.problems.len(), 1);
    }
}
