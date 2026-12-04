use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::hash::joaat;
use palmetto_rt::layout::game as cmd;
use palmetto_rt::layout::Command;

use crate::{Error, Game, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Stat {
    pub base: u32,
    pub item: u32,
    pub scope: u32,
}

impl Stat {
    pub const fn new(base: u32, item: u32, scope: u32) -> Self {
        Stat { base, item, scope }
    }

    pub fn named(base: &str, item: &str, scope: &str) -> Self {
        let h = |s: &str| if s.is_empty() { 0 } else { joaat(s) };
        Stat { base: h(base), item: h(item), scope: h(scope) }
    }

    fn call(&self, c: &Command, extra: impl FnOnce(&mut Args)) -> bool {
        let id: [u32; 4] = [self.base, self.item, self.scope, u32::MAX];
        let mut a = Args::new();
        a.ptr(id.as_ptr());
        extra(&mut a);
        unsafe { raw::call(c, &a, 1) }.bool()
    }

    pub fn exists(&self, _: &Game<'_>) -> bool {
        self.call(&cmd::STAT_IS_VALID, |_| {})
    }

    pub fn int(&self, _: &Game<'_>) -> Option<i32> {
        let mut v = 0i32;
        let p = &mut v as *mut i32;
        self.call(&cmd::STAT_GET_INT, |a| {
            a.ptr(p);
        })
        .then_some(v)
    }

    pub fn float(&self, _: &Game<'_>) -> Option<f32> {
        let mut v = 0f32;
        let p = &mut v as *mut f32;
        self.call(&cmd::STAT_GET_FLOAT, |a| {
            a.ptr(p);
        })
        .then_some(v)
    }

    pub fn bool(&self, _: &Game<'_>) -> Option<bool> {
        let mut v = 0u8;
        let p = &mut v as *mut u8;
        self.call(&cmd::STAT_GET_BOOL, |a| {
            a.ptr(p);
        })
        .then_some(v != 0)
    }
}

pub fn autosave(_: &Game<'_>) -> Result<()> {
    if unsafe { raw::call(&cmd::DO_AUTOSAVE, &Args::new(), 1) }.bool() {
        Ok(())
    } else {
        Err(Error::Refused("the game can't save right now"))
    }
}

pub fn is_saving(_: &Game<'_>) -> bool {
    unsafe { raw::call(&cmd::IS_AUTOSAVE_IN_PROGRESS, &Args::new(), 1) }.bool()
}

pub const MAX_CONFIG_FLAG: u32 = 1115;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_ids_are_twelve_bytes_of_hashes() {
        assert_eq!(core::mem::size_of::<Stat>(), 12);
        assert_eq!(Stat::named("", "", ""), Stat::new(0, 0, 0));
        assert_eq!(Stat::named("OFF", "", "").base, 0x077E_9145);
    }
}
