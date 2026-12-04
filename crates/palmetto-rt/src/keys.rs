use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

macro_rules! keys {
    ($( $(#[$m:meta])* $v:ident = $vk:literal, $name:literal $(| $alias:literal)* ;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Key { $( $(#[$m])* $v ),* }

        impl Key {
            pub const ALL: &'static [Key] = &[ $( Key::$v ),* ];

            pub const fn vk(self) -> u8 {
                match self { $( Key::$v => $vk ),* }
            }

            pub const fn name(self) -> &'static str {
                match self { $( Key::$v => $name ),* }
            }

            pub fn from_name(s: &str) -> Option<Key> {
                $(
                    if s.eq_ignore_ascii_case($name) $(|| s.eq_ignore_ascii_case($alias))* {
                        return Some(Key::$v);
                    }
                )*
                None
            }
        }
    };
}

keys! {
    Backspace = 0x08, "Backspace";
    Tab = 0x09, "Tab";
    Enter = 0x0D, "Enter" | "Return";
    Shift = 0x10, "Shift";
    Ctrl = 0x11, "Ctrl" | "Control";
    Alt = 0x12, "Alt";
    Pause = 0x13, "Pause";
    CapsLock = 0x14, "CapsLock";
    Escape = 0x1B, "Escape" | "Esc";
    Space = 0x20, "Space";
    PageUp = 0x21, "PageUp" | "PgUp";
    PageDown = 0x22, "PageDown" | "PgDn";
    End = 0x23, "End";
    Home = 0x24, "Home";
    Left = 0x25, "Left";
    Up = 0x26, "Up";
    Right = 0x27, "Right";
    Down = 0x28, "Down";
    Insert = 0x2D, "Insert" | "Ins";
    Delete = 0x2E, "Delete" | "Del";
    D0 = 0x30, "0"; D1 = 0x31, "1"; D2 = 0x32, "2"; D3 = 0x33, "3"; D4 = 0x34, "4";
    D5 = 0x35, "5"; D6 = 0x36, "6"; D7 = 0x37, "7"; D8 = 0x38, "8"; D9 = 0x39, "9";
    A = 0x41, "A"; B = 0x42, "B"; C = 0x43, "C"; D = 0x44, "D"; E = 0x45, "E"; F = 0x46, "F";
    G = 0x47, "G"; H = 0x48, "H"; I = 0x49, "I"; J = 0x4A, "J"; K = 0x4B, "K"; L = 0x4C, "L";
    M = 0x4D, "M"; N = 0x4E, "N"; O = 0x4F, "O"; P = 0x50, "P"; Q = 0x51, "Q"; R = 0x52, "R";
    S = 0x53, "S"; T = 0x54, "T"; U = 0x55, "U"; V = 0x56, "V"; W = 0x57, "W"; X = 0x58, "X";
    Y = 0x59, "Y"; Z = 0x5A, "Z";
    Numpad0 = 0x60, "Numpad0" | "Num0"; Numpad1 = 0x61, "Numpad1" | "Num1";
    Numpad2 = 0x62, "Numpad2" | "Num2"; Numpad3 = 0x63, "Numpad3" | "Num3";
    Numpad4 = 0x64, "Numpad4" | "Num4"; Numpad5 = 0x65, "Numpad5" | "Num5";
    Numpad6 = 0x66, "Numpad6" | "Num6"; Numpad7 = 0x67, "Numpad7" | "Num7";
    Numpad8 = 0x68, "Numpad8" | "Num8"; Numpad9 = 0x69, "Numpad9" | "Num9";
    NumpadMultiply = 0x6A, "NumpadMultiply" | "NumpadStar";
    NumpadAdd = 0x6B, "NumpadAdd" | "NumpadPlus";
    NumpadSubtract = 0x6D, "NumpadSubtract" | "NumpadMinus";
    NumpadDecimal = 0x6E, "NumpadDecimal" | "NumpadDot";
    NumpadDivide = 0x6F, "NumpadDivide" | "NumpadSlash";
    F1 = 0x70, "F1"; F2 = 0x71, "F2"; F3 = 0x72, "F3"; F4 = 0x73, "F4";
    F5 = 0x74, "F5"; F6 = 0x75, "F6"; F7 = 0x76, "F7"; F8 = 0x77, "F8";
    F9 = 0x78, "F9"; F10 = 0x79, "F10"; F11 = 0x7A, "F11"; F12 = 0x7B, "F12";
    Comma = 0xBC, "Comma";
    Minus = 0xBD, "Minus";
    Period = 0xBE, "Period";
}

impl Key {
    pub const fn is_modifier(self) -> bool {
        matches!(self, Key::Ctrl | Key::Shift | Key::Alt)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    pub const fn new(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }
    pub const fn ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }
    pub const fn shift(mut self) -> Self {
        self.shift = true;
        self
    }
    pub const fn alt(mut self) -> Self {
        self.alt = true;
        self
    }

    pub fn is_held(&self, ks: &dyn KeyState) -> bool {
        ks.is_down(self.key)
            && ks.is_down(Key::Ctrl) == self.ctrl
            && ks.is_down(Key::Shift) == self.shift
            && ks.is_down(Key::Alt) == self.alt
    }
}

impl From<Key> for Chord {
    fn from(k: Key) -> Self {
        Self::new(k)
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl && self.key != Key::Ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.shift && self.key != Key::Shift {
            f.write_str("Shift+")?;
        }
        if self.alt && self.key != Key::Alt {
            f.write_str("Alt+")?;
        }
        f.write_str(self.key.name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChordError {
    Empty,
    UnknownKey,
    NeedsOneKey,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ChordError::Empty => "empty key binding",
            ChordError::UnknownKey => "unknown key name",
            ChordError::NeedsOneKey => "a binding is modifiers plus exactly one key, e.g. Ctrl+F5",
        })
    }
}

impl FromStr for Chord {
    type Err = ChordError;
    fn from_str(s: &str) -> Result<Self, ChordError> {
        let s = s.trim();
        if s.is_empty() {
            return Err(ChordError::Empty);
        }
        let (mut ctrl, mut shift, mut alt, mut key) = (false, false, false, None);
        for part in s.split('+').map(str::trim) {
            let k = Key::from_name(part).ok_or(ChordError::UnknownKey)?;
            match k {
                Key::Ctrl => ctrl = true,
                Key::Shift => shift = true,
                Key::Alt => alt = true,
                k if key.is_none() => key = Some(k),
                _ => return Err(ChordError::NeedsOneKey),
            }
        }
        let key = match key {
            Some(k) => k,
            None if [ctrl, shift, alt].iter().filter(|&&b| b).count() == 1 => {
                let k = if ctrl {
                    Key::Ctrl
                } else if shift {
                    Key::Shift
                } else {
                    Key::Alt
                };
                return Ok(Chord::new(k).with_modifier_of(k));
            }
            None => return Err(ChordError::NeedsOneKey),
        };
        Ok(Chord { key, ctrl, shift, alt })
    }
}

impl Chord {
    const fn with_modifier_of(mut self, k: Key) -> Self {
        match k {
            Key::Ctrl => self.ctrl = true,
            Key::Shift => self.shift = true,
            Key::Alt => self.alt = true,
            _ => {}
        }
        self
    }
}

pub fn parse_binding(s: &str) -> Result<Option<Chord>, ChordError> {
    if s.trim().eq_ignore_ascii_case("none") || s.trim().eq_ignore_ascii_case("unbound") {
        return Ok(None);
    }
    s.parse().map(Some)
}

pub trait KeyState {
    fn is_down(&self, key: Key) -> bool;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Unavailable;

impl KeyState for Unavailable {
    fn is_down(&self, _: Key) -> bool {
        false
    }
}

#[derive(Clone)]
pub struct KeyTable(pub [u8; 256]);

impl KeyTable {
    pub fn from_double_buffer(buffers: &[u8; 512], current: u32) -> Self {
        let at = 256 * (current & 1) as usize;
        let mut t = [0u8; 256];
        t.copy_from_slice(&buffers[at..at + 256]);
        Self(t)
    }

    fn vk_down(&self, vk: u8) -> bool {
        self.0[vk as usize] & palmetto_layout::game::KEY_DOWN != 0
    }
}

fn sided(key: Key) -> &'static [u8] {
    match key {
        Key::Shift => &[0xA0, 0xA1],
        Key::Ctrl => &[0xA2, 0xA3],
        Key::Alt => &[0xA4, 0xA5],
        _ => &[],
    }
}

impl KeyState for KeyTable {
    fn is_down(&self, key: Key) -> bool {
        self.vk_down(key.vk()) || sided(key).iter().any(|&vk| self.vk_down(vk))
    }
}

pub fn read_game_keyboard() -> KeyTable {
    use crate::link::game_addr;
    use palmetto_layout::game::{KEYBOARD_BUFFER, KEYBOARD_CURRENT, KEYBOARD_STATE};
    unsafe {
        let index = || core::ptr::read_volatile(game_addr(KEYBOARD_CURRENT) as *const u32);
        let mut buffers = [0u8; 2 * KEYBOARD_BUFFER];
        let mut current = index();
        for _ in 0..4 {
            core::ptr::copy_nonoverlapping(game_addr(KEYBOARD_STATE) as *const u8, buffers.as_mut_ptr(), buffers.len());
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
            let after = index();
            if after == current {
                break;
            }
            current = after;
        }
        KeyTable::from_double_buffer(&buffers, current)
    }
}

#[derive(Clone, Debug, Default)]
pub struct KeyPresses {
    held: Vec<Key>,
    released: Vec<(Key, u64)>,
}

impl KeyPresses {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(&mut self, ks: &dyn KeyState) {
        self.held = Key::ALL.iter().copied().filter(|&k| ks.is_down(k)).collect();
        self.released.clear();
    }

    pub fn poll(&mut self, ks: &dyn KeyState, now_ms: u64) -> Vec<Key> {
        self.released.retain(|&(_, at)| now_ms.saturating_sub(at) < RELEASE_DEBOUNCE_MS);
        let mut pressed = Vec::new();
        let mut held = Vec::new();
        for &k in Key::ALL {
            let down = ks.is_down(k);
            let was = self.held.contains(&k);
            if down {
                held.push(k);
                if !was && !self.released.iter().any(|&(r, _)| r == k) {
                    pressed.push(k);
                }
            } else if was {
                self.released.push((k, now_ms));
            }
        }
        self.held = held;
        pressed
    }
}

#[derive(Clone, Debug, Default)]
pub struct Hotkeys {
    bindings: Vec<Option<Chord>>,
    held: Vec<bool>,
    released_at: Vec<Option<u64>>,
}

pub const RELEASE_DEBOUNCE_MS: u64 = 50;

impl Hotkeys {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, chord: Option<Chord>) -> usize {
        self.bindings.push(chord);
        self.held.push(false);
        self.released_at.push(None);
        self.bindings.len() - 1
    }

    pub fn rebind(&mut self, index: usize, chord: Option<Chord>) {
        self.bindings[index] = chord;
        self.held[index] = false;
        self.released_at[index] = None;
    }

    pub fn binding(&self, index: usize) -> Option<Chord> {
        self.bindings[index]
    }

    pub fn poll(&mut self, ks: &dyn KeyState) -> Vec<usize> {
        self.poll_inner(ks, None)
    }

    pub fn poll_at(&mut self, ks: &dyn KeyState, now_ms: u64) -> Vec<usize> {
        self.poll_inner(ks, Some(now_ms))
    }

    fn poll_inner(&mut self, ks: &dyn KeyState, now_ms: Option<u64>) -> Vec<usize> {
        let mut fired = Vec::new();
        for (i, b) in self.bindings.iter().enumerate() {
            let down = b.is_some_and(|c| c.is_held(ks));
            if down && !self.held[i] {
                let settled = match (now_ms, self.released_at[i]) {
                    (Some(now), Some(at)) => now.saturating_sub(at) >= RELEASE_DEBOUNCE_MS,
                    _ => true,
                };
                if settled {
                    fired.push(i);
                }
            } else if !down && self.held[i] {
                self.released_at[i] = now_ms;
            }
            self.held[i] = down;
        }
        fired
    }

    pub fn conflicts(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (i, a) in self.bindings.iter().enumerate() {
            for (j, b) in self.bindings.iter().enumerate().skip(i + 1) {
                if a.is_some() && a == b {
                    out.push((i, j));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

    #[derive(Default)]
    struct Fake(RefCell<Vec<Key>>);
    impl Fake {
        fn set(&self, keys: &[Key]) {
            *self.0.borrow_mut() = keys.to_vec();
        }
    }
    impl KeyState for Fake {
        fn is_down(&self, key: Key) -> bool {
            self.0.borrow().contains(&key)
        }
    }

    #[test]
    fn names_and_codes() {
        assert_eq!(Key::F5.vk(), 0x74);
        assert_eq!(Key::from_name("f12"), Some(Key::F12));
        assert_eq!(Key::from_name("num5"), Some(Key::Numpad5));
        assert_eq!(Key::from_name("esc"), Some(Key::Escape));
        assert_eq!(Key::from_name("F13"), None);
        for k in Key::ALL {
            assert_eq!(Key::from_name(k.name()), Some(*k), "{k:?}");
            assert_eq!(Key::ALL.iter().filter(|o| o.vk() == k.vk()).count(), 1, "{k:?} code reused");
        }
    }

    #[test]
    fn chords_parse_and_print() {
        assert_eq!("F5".parse(), Ok(Chord::new(Key::F5)));
        assert_eq!(" ctrl + shift+K ".parse(), Ok(Chord::new(Key::K).ctrl().shift()));
        assert_eq!("Alt".parse::<Chord>().map(|c| c.to_string()), Ok("Alt".into()));
        assert_eq!("Ctrl+Shift".parse::<Chord>(), Err(ChordError::NeedsOneKey));
        assert_eq!("F5+F6".parse::<Chord>(), Err(ChordError::NeedsOneKey));
        assert_eq!("Hyper+F5".parse::<Chord>(), Err(ChordError::UnknownKey));
        assert_eq!("".parse::<Chord>(), Err(ChordError::Empty));
        assert_eq!(Chord::new(Key::F7).alt().ctrl().to_string(), "Ctrl+Alt+F7");
        for s in ["F1", "Alt", "Ctrl+F1", "Ctrl+Shift+Alt+Numpad9", "Shift+Space"] {
            assert_eq!(s.parse::<Chord>().unwrap().to_string(), s);
        }
        assert_eq!(parse_binding("None"), Ok(None));
        assert_eq!(parse_binding("F2"), Ok(Some(Chord::new(Key::F2))));
    }

    #[test]
    fn presses_fire_once_per_press() {
        let ks = Fake::default();
        let mut h = Hotkeys::new();
        let f5 = h.add(Some(Key::F5.into()));
        let ctrl_f5 = h.add(Some(Chord::new(Key::F5).ctrl()));
        let unbound = h.add(None);
        assert!(h.poll(&ks).is_empty());
        ks.set(&[Key::F5]);
        assert_eq!(h.poll(&ks), vec![f5]);
        assert!(h.poll(&ks).is_empty(), "held: no repeat");
        ks.set(&[]);
        assert!(h.poll(&ks).is_empty());
        ks.set(&[Key::Ctrl, Key::F5]);
        assert_eq!(h.poll(&ks), vec![ctrl_f5], "exact modifiers");
        ks.set(&[Key::F5]);
        assert_eq!(h.poll(&ks), vec![f5], "releasing Ctrl while F5 is down counts as an F5 press");
        let _ = unbound;
    }

    #[test]
    fn rebinding_and_conflicts() {
        let ks = Fake::default();
        let mut h = Hotkeys::new();
        let a = h.add(Some(Key::F5.into()));
        let b = h.add(Some(Key::F6.into()));
        h.rebind(b, Some(Key::F5.into()));
        assert_eq!(h.conflicts(), vec![(a, b)]);
        h.rebind(a, None);
        assert!(h.conflicts().is_empty());
        ks.set(&[Key::F5]);
        assert_eq!(h.poll(&ks), vec![b]);
    }

    #[test]
    fn game_key_table() {
        let mut bufs = [0u8; 512];
        bufs[0x74] = 0x80;
        bufs[256 + 0x75] = 0x80;
        bufs[256 + 0xA3] = 0x80;
        bufs[256 + 0x41] = 0x01;
        let t0 = KeyTable::from_double_buffer(&bufs, 0);
        assert!(t0.is_down(Key::F5) && !t0.is_down(Key::F6));
        let t1 = KeyTable::from_double_buffer(&bufs, 1);
        assert!(!t1.is_down(Key::F5) && t1.is_down(Key::F6) && t1.is_down(Key::Ctrl) && !t1.is_down(Key::A));
        assert!(Chord::new(Key::F6).ctrl().is_held(&t1));
        assert!(KeyTable::from_double_buffer(&bufs, 3).is_down(Key::F6));

        let mut h = Hotkeys::new();
        h.add(Some(Chord::new(Key::F6).ctrl()));
        assert_eq!(h.poll(&t1), vec![0]);
        assert!(h.poll(&t1).is_empty());
        assert!(h.poll(&t0).is_empty());
        assert_eq!(h.poll(&t1), vec![0]);
    }

    #[test]
    fn unavailable_is_all_up() {
        assert!(Key::ALL.iter().all(|&k| !Unavailable.is_down(k)));
    }

    #[test]
    fn short_releases_are_not_presses() {
        let mut h = Hotkeys::new();
        let a = h.add(Some(Chord::new(Key::F5)));
        let ks = Fake::default();
        ks.set(&[Key::F5]);
        assert_eq!(h.poll_at(&ks, 1000), vec![a]);
        ks.set(&[]);
        assert!(h.poll_at(&ks, 1010).is_empty());
        ks.set(&[Key::F5]);
        assert!(h.poll_at(&ks, 1010 + RELEASE_DEBOUNCE_MS - 1).is_empty(), "a blip, not a press");
        ks.set(&[]);
        assert!(h.poll_at(&ks, 1100).is_empty());
        ks.set(&[Key::F5]);
        assert_eq!(h.poll_at(&ks, 1100 + RELEASE_DEBOUNCE_MS), vec![a], "a real second press");
    }

    #[test]
    fn every_key_press_once_with_debounce() {
        let mut p = KeyPresses::new();
        let ks = Fake::default();
        ks.set(&[Key::F4]);
        p.sync(&ks);
        assert!(p.poll(&ks, 0).is_empty(), "keys held when synced don't count");
        ks.set(&[Key::F4, Key::Down]);
        assert_eq!(p.poll(&ks, 10), vec![Key::Down]);
        assert!(p.poll(&ks, 20).is_empty(), "held: once");
        ks.set(&[]);
        assert!(p.poll(&ks, 30).is_empty());
        ks.set(&[Key::Down]);
        assert!(p.poll(&ks, 30 + RELEASE_DEBOUNCE_MS - 1).is_empty(), "a blip");
        ks.set(&[]);
        p.poll(&ks, 200);
        ks.set(&[Key::Down, Key::A]);
        assert_eq!(p.poll(&ks, 200 + RELEASE_DEBOUNCE_MS), vec![Key::Down, Key::A], "in Key::ALL order");
    }
}
