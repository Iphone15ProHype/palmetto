use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::layout::game as cmd;
use palmetto_rt::math::Vec3;

use crate::{Error, Game, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Interior(u32);

impl Interior {
    pub fn id(self) -> u32 {
        self.0
    }

    pub fn location(self) -> Result<(Vec3, u64)> {
        let mut out = [0u64; 3];
        let p = out.as_mut_ptr();
        let mut a = Args::new();
        a.u32(self.0).ptr(p).ptr(unsafe { p.add(2) });
        unsafe { raw::call(&cmd::GET_INTERIOR_LOCATION_AND_NAME, &a, 0) };
        if out[2] == 0 {
            return Err(Error::EntityGone);
        }
        let f = |v: u64| f32::from_bits(v as u32);
        Ok((Vec3::new(f(out[0]), f(out[0] >> 32), f(out[1])), out[2]))
    }

    pub fn is_ready(self) -> bool {
        let mut a = Args::new();
        a.u32(self.0);
        unsafe { raw::call(&cmd::IS_INTERIOR_READY, &a, 1) }.bool()
    }

    fn set_call(self, c: &palmetto_rt::layout::Command, set: u32, slots: u32) -> raw::Results {
        let mut a = Args::new();
        a.u32(self.0).u32(set);
        unsafe { raw::call(c, &a, slots) }
    }

    pub fn set_entity_set(self, set: u32, on: bool) {
        let c = if on { &cmd::ACTIVATE_INTERIOR_ENTITY_SET } else { &cmd::DEACTIVATE_INTERIOR_ENTITY_SET };
        self.set_call(c, set, 0);
    }

    pub fn is_entity_set_on(self, set: u32) -> bool {
        self.set_call(&cmd::IS_INTERIOR_ENTITY_SET_ACTIVE, set, 1).bool()
    }
}

impl Game<'_> {
    pub fn interior_by_name(&self, name: u64) -> Option<Interior> {
        let mut a = Args::new();
        a.u64(name);
        let h = unsafe { raw::call(&cmd::GET_INTERIOR_FROM_NAME, &a, 1) }.u32();
        (h != 0).then_some(Interior(h))
    }
}
