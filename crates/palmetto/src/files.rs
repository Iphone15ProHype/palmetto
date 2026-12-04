use alloc::string::String;
use alloc::vec::Vec;

use palmetto_rt::command as raw;
use palmetto_rt::engine::files as f;
use palmetto_rt::layout::game as g;
use palmetto_rt::sys;

use crate::commands::Args;
use crate::{Error, Game, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DataFileKind {
    TimecycleModifiers,
}

impl DataFileKind {
    pub fn type_id(self) -> i32 {
        match self {
            DataFileKind::TimecycleModifiers => g::data_file::TYPE_TIMECYCLE_MODIFIERS,
        }
    }
}

pub struct DataFile {
    kind: DataFileKind,
    path: String,
    record: f::DataFile,
}

impl DataFile {
    pub fn kind(&self) -> DataFileKind {
        self.kind
    }
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl core::fmt::Debug for DataFile {
    fn fmt(&self, fm: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(fm, "DataFile({:?}, {})", self.kind, self.path)
    }
}

pub fn game_folder() -> String {
    char::decode_utf16(sys::exe_dir()).map(|c| c.unwrap_or('?')).collect()
}

impl Game<'_> {
    pub fn file_exists(&self, path: &str) -> bool {
        f::exists(path)
    }

    pub fn mount_folder(&self, prefix: &str, folder: &str) -> Result<()> {
        if f::is_game_prefix(prefix) {
            return Err(Error::InvalidArgument("that prefix is the game's own"));
        }
        f::mount_folder(prefix, folder).map_err(|e| match e {
            f::MountError::BadName => Error::InvalidArgument("the prefix is name:/ (letters, digits, _), the folder at most 240 bytes"),
            f::MountError::TableFull => Error::Refused("the game's mount table is full"),
            f::MountError::OutOfMemory => Error::Refused("out of memory"),
            f::MountError::Refused => Error::Refused("the game didn't mount the folder"),
        })
    }

    pub fn mount_game_folder(&self, prefix: &str, sub: &str) -> Result<()> {
        let mut path = game_folder();
        if path.is_empty() {
            return Err(Error::Unsupported("the game folder is unknown"));
        }
        path.push_str(sub.trim_start_matches(['/', '\\']));
        self.mount_folder(prefix, &path)
    }

    pub fn unmount(&self, prefix: &str) -> Result<()> {
        if f::unmount(prefix) {
            Ok(())
        } else {
            Err(Error::InvalidArgument("not a prefix a mod can unmount"))
        }
    }

    pub fn mounted_devices(&self, prefix: &str) -> u32 {
        f::devices_on(prefix)
    }

    pub fn load_data_file(&self, kind: DataFileKind, path: &str) -> Result<DataFile> {
        let record = f::DataFile::new(kind.type_id(), path.as_bytes())
            .ok_or(Error::InvalidArgument("the path is at most 127 bytes, without NULs"))?;
        if !f::exists(path) {
            return Err(Error::NotFound);
        }
        record.load();
        Ok(DataFile { kind, path: path.into(), record })
    }

    pub fn load_data_bytes(&self, kind: DataFileKind, name: &str, data: &'static [u8]) -> Result<DataFile> {
        let url = f::memory_path(data, name).ok_or(Error::InvalidArgument("the name is at most 64 bytes"))?;
        let path = String::from_utf8(url).map_err(|_| Error::InvalidArgument("the name isn't UTF-8"))?;
        self.load_data_file(kind, &path)
    }

    pub fn unload_data_file(&self, file: DataFile) {
        file.record.unload();
    }

    pub fn timecycle_modifier_defined(&self, name: &str) -> bool {
        f::timecycle_modifier_index(f::hash_ns(0, name)).is_some()
    }

    pub fn set_timecycle_modifier(&self, name: &str) -> Result<()> {
        self.set_timecycle_modifier_hash(f::hash_ns(0, name))
    }

    pub fn set_timecycle_modifier_hash(&self, hash: u32) -> Result<()> {
        if f::timecycle_modifier_index(hash).is_none() {
            return Err(Error::NotFound);
        }
        let mut a = Args::new();
        a.u32(hash);
        unsafe { raw::call(&g::SET_TIMECYCLE_MODIFIER, &a, 0) };
        Ok(())
    }

    pub fn set_timecycle_modifier_strength(&self, strength: f32) -> Result<()> {
        if !(0.0..=1.0).contains(&strength) {
            return Err(Error::InvalidArgument("the strength is 0 to 1"));
        }
        let mut a = Args::new();
        a.f32(strength);
        unsafe { raw::call(&g::SET_TIMECYCLE_MODIFIER_STRENGTH, &a, 0) };
        Ok(())
    }

    pub fn clear_timecycle_modifier(&self) {
        unsafe { raw::call(&g::CLEAR_TIMECYCLE_MODIFIER, &Args::new(), 0) };
    }

    pub fn timecycle_modifier_index(&self) -> Option<u32> {
        let i = unsafe { raw::call(&g::GET_TIMECYCLE_MODIFIER_INDEX, &Args::new(), 1) }.i32();
        u32::try_from(i).ok()
    }

    pub fn timecycle_modifier_index_of(&self, name: &str) -> Option<u32> {
        f::timecycle_modifier_index(f::hash_ns(0, name))
    }
}

pub fn read_leaked(path: &str, max: usize) -> Option<&'static [u8]> {
    let wide: Vec<u16> = path.encode_utf16().collect();
    let data = sys::read_file(&sys::WidePath::join(&[&wide], ""), max)?;
    Some(Vec::leak(data))
}
