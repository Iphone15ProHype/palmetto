use alloc::boxed::Box;
use alloc::vec::Vec;

use palmetto_layout::game::{self as g, data_file as df, device_relative as dr, mount};
use palmetto_layout::Site;

use super::rd;
use crate::link::game_addr;

pub fn c_path(s: &str, max: usize) -> Option<Vec<u8>> {
    if s.len() > max || s.as_bytes().contains(&0) {
        return None;
    }
    let mut v = Vec::with_capacity(s.len() + 1);
    v.extend_from_slice(s.as_bytes());
    v.push(0);
    Some(v)
}

pub fn exists(path: &str) -> bool {
    let Some(p) = c_path(path, 255) else {
        return false;
    };
    let mgr = game_fn!(g::ASSET_MANAGER, fn() -> usize)();
    if mgr == 0 {
        return false;
    }
    game_fn!(g::ASSET_EXISTS, fn(usize, *const u8, *const u8) -> bool)(mgr, p.as_ptr(), b"\0".as_ptr())
}

pub fn hash_ns(ns: u32, name: &str) -> u32 {
    let Some(p) = c_path(name, 255) else {
        return 0;
    };
    game_fn!(g::HASH32_NS, fn(u32, *const u8) -> u32)(ns, p.as_ptr())
}

pub fn memory_path(data: &'static [u8], name: &str) -> Option<Vec<u8>> {
    let n = c_path(name, 64)?;
    let len = i32::try_from(data.len()).ok()?;
    let mut url = [0u8; 160];
    game_fn!(g::MEMORY_URL, fn(*mut u8, u32, *const u8, i32, u8, *const u8) -> usize)(
        url.as_mut_ptr(),
        url.len() as u32,
        data.as_ptr(),
        len,
        0,
        n.as_ptr(),
    );
    let end = url.iter().position(|&b| b == 0)?;
    (end > 0).then(|| url[..end].to_vec())
}

fn with_mount_table<R>(f: impl FnOnce(usize) -> R) -> R {
    let lock = game_addr(g::MOUNT_LOCK);
    game_fn!(g::LOCK_ENTER, fn(usize))(lock);
    let r = f(game_addr(g::MOUNT_TABLE));
    game_fn!(g::LOCK_LEAVE, fn(usize))(lock);
    r
}

pub fn mount_usage() -> (u32, u32) {
    with_mount_table(|t| unsafe { (rd::<i32>(t + mount::COUNT).max(0) as u32, rd::<u32>(t + mount::CAPACITY)) })
}

pub fn devices_on(prefix: &str) -> u32 {
    with_mount_table(|t| unsafe {
        let n = rd::<i32>(t + mount::COUNT).max(0) as usize;
        let entries = rd::<usize>(t + mount::ENTRIES);
        if entries == 0 {
            return 0;
        }
        for i in 0..n.min(4096) {
            let e = entries + i * mount::ENTRY_SIZE;
            let p = rd::<usize>(e + mount::ENTRY_PREFIX);
            if p != 0 && c_str_eq_ignore_case(p, prefix.as_bytes()) {
                return rd::<i32>(e + mount::ENTRY_DEVICE_COUNT).max(0) as u32;
            }
        }
        0
    })
}

unsafe fn c_str_eq_ignore_case(p: usize, s: &[u8]) -> bool {
    for (i, &c) in s.iter().enumerate() {
        let b = rd::<u8>(p + i);
        if b == 0 || !b.eq_ignore_ascii_case(&c) {
            return false;
        }
    }
    rd::<u8>(p + s.len()) == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountError {
    BadName,
    TableFull,
    OutOfMemory,
    Refused,
}

pub fn mount_folder(prefix: &str, folder: &str) -> Result<(), MountError> {
    if !valid_prefix(prefix) {
        return Err(MountError::BadName);
    }
    let folder = folder.trim_end_matches(['/', '\\']);
    let f = c_path(folder, 240).ok_or(MountError::BadName)?;
    let p = c_path(prefix, mount::PREFIX_MAX).ok_or(MountError::BadName)?;
    let p: &'static [u8] = Box::leak(p.into_boxed_slice());
    with_mount_table(|t| {
        let (count, cap) = unsafe { (rd::<i32>(t + mount::COUNT).max(0) as u32, rd::<u32>(t + mount::CAPACITY)) };
        if cap == 0 || count + 4 > cap {
            return Err(MountError::TableFull);
        }
        let dev = game_fn!(g::GAME_ALLOC, fn(usize) -> usize)(dr::SIZE);
        if dev == 0 {
            return Err(MountError::OutOfMemory);
        }
        unsafe { core::ptr::write_bytes(dev as *mut u8, 0, dr::SIZE) };
        game_fn!(g::DEVICE_RELATIVE_CTOR, fn(usize) -> usize)(dev);
        game_fn!(g::DEVICE_RELATIVE_INIT, fn(usize, *const u8, bool, usize))(dev, f.as_ptr(), true, 0);
        if game_fn!(g::DEVICE_MOUNT_AS, fn(usize, *const u8) -> bool)(dev, p.as_ptr()) {
            Ok(())
        } else {
            Err(MountError::Refused)
        }
    })
}

pub fn unmount(prefix: &str) -> bool {
    if !valid_prefix(prefix) || is_game_prefix(prefix) {
        return false;
    }
    let Some(p) = c_path(prefix, mount::PREFIX_MAX) else {
        return false;
    };
    game_fn!(g::DEVICE_UNMOUNT, fn(*const u8))(p.as_ptr());
    true
}

pub fn valid_prefix(prefix: &str) -> bool {
    let Some(name) = prefix.strip_suffix(":/") else {
        return false;
    };
    (1..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn is_game_prefix(prefix: &str) -> bool {
    let name = prefix.trim_end_matches(":/").to_ascii_lowercase();
    const GAME: &[&str] = &[
        "common", "platform", "commoncrc", "platformcrc", "update", "audio", "extra", "memory", "img", "imgps",
        "americas", "core", "xbsx", "tx", "xg", "rom", "app", "game",
    ];
    GAME.contains(&name.as_str())
        || name.starts_with("dlc")
        || name.ends_with("_common")
        || name.ends_with("_platform")
        || name.ends_with("crc")
}

pub struct DataFile(Box<Record>);

#[repr(C, align(16))]
struct Record([u8; 256]);

const _: () = assert!(df::SIZE <= 256 && df::TYPE + 4 <= 256 && df::PATH_MAX <= df::TYPE);

impl DataFile {
    pub fn new(kind: i32, path: &[u8]) -> Option<Self> {
        let path = match path.last() {
            Some(0) => &path[..path.len() - 1],
            _ => path,
        };
        if path.len() >= df::PATH_MAX || path.contains(&0) || !(0..682).contains(&kind) {
            return None;
        }
        let mut r = Box::new(Record([0; 256]));
        r.0[df::PATH..df::PATH + path.len()].copy_from_slice(path);
        r.0[df::TYPE..df::TYPE + 4].copy_from_slice(&kind.to_le_bytes());
        Some(Self(r))
    }

    fn ptr(&self) -> *const u8 {
        self.0 .0.as_ptr()
    }

    pub fn load(&self) {
        game_fn!(g::DATA_FILE_LOAD, fn(*const u8))(self.ptr());
    }

    pub fn unload(&self) {
        game_fn!(g::DATA_FILE_UNLOAD, fn(*const u8))(self.ptr());
    }
}

pub fn timecycle_modifier_index(name_hash: u32) -> Option<u32> {
    let i = game_fn!(g::TIMECYCLE_MODIFIER_INDEX, fn(usize, u32) -> u32)(game_addr(g::TIMECYCLE_MODIFIERS), name_hash);
    (i != u32::MAX).then_some(i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes() {
        assert!(valid_prefix("mymod:/"));
        assert!(valid_prefix("my_mod2:/"));
        assert!(!valid_prefix("mymod:"));
        assert!(!valid_prefix(":/"));
        assert!(!valid_prefix("my mod:/"));
        assert!(!valid_prefix("a/b:/"));
        assert!(is_game_prefix("common:/"));
        assert!(is_game_prefix("PLATFORM:/"));
        assert!(is_game_prefix("dlc_cars:/"));
        assert!(is_game_prefix("core_common:/"));
        assert!(!is_game_prefix("mymod:/"));
    }

    #[test]
    fn paths() {
        assert_eq!(c_path("ab", 2).unwrap(), b"ab\0");
        assert!(c_path("abc", 2).is_none());
        assert!(c_path("a\0b", 9).is_none());
    }

    #[test]
    fn records() {
        let f = DataFile::new(g::data_file::TYPE_TIMECYCLE_MODIFIERS, b"mymod:/tc.xml\0").unwrap();
        let r = &f.0 .0;
        assert_eq!(&r[..14], b"mymod:/tc.xml\0");
        assert_eq!(i32::from_le_bytes(r[df::TYPE..df::TYPE + 4].try_into().unwrap()), 25);
        assert!(DataFile::new(25, &[b'a'; 128]).is_none());
        assert!(DataFile::new(682, b"x").is_none());
        assert!(DataFile::new(-1, b"x").is_none());
    }
}
