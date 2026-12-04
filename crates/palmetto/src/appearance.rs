use alloc::vec::Vec;

use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::layout::game as cmd;

use crate::{Error, Game, Ped, Result, ScriptHandle};

pub const APPLY_TIMEOUT_MS: u64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    pub hash: u32,
    pub variant: u32,
}

impl Item {
    fn slot(self) -> u64 {
        self.hash as u64 | (self.variant as u64) << 32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Outfit {
    handle: u32,
}

fn ped_handle(p: &Ped<'_>) -> Result<ScriptHandle> {
    p.entity().handle()
}

impl Outfit {
    pub fn new(_: &Game<'_>) -> Result<Outfit> {
        let h = unsafe { raw::call(&cmd::OUTFIT_CREATE, &Args::new(), 1) }.u32();
        if h & 0xFFFF == 0xFFFF {
            return Err(Error::Refused("no free outfit"));
        }
        Ok(Outfit { handle: h })
    }

    pub fn of(g: &Game<'_>, ped: &Ped<'_>) -> Result<Outfit> {
        let o = Outfit::new(g)?;
        let mut a = Args::new();
        a.handle(ped_handle(ped).inspect_err(|_| o.release(g))?).u32(o.handle);
        if unsafe { raw::call(&cmd::OUTFIT_CAPTURE_PED, &a, 1) }.bool() {
            Ok(o)
        } else {
            o.release(g);
            Err(Error::Refused("the ped's clothes can't be read"))
        }
    }

    pub fn handle(self) -> u32 {
        self.handle
    }

    pub fn items(self, _: &Game<'_>) -> Vec<Item> {
        unsafe { palmetto_rt::engine::outfit_items(self.handle) }
            .unwrap_or_default()
            .into_iter()
            .map(|[hash, variant]| Item { hash, variant })
            .collect()
    }

    fn edit(self, c: &palmetto_rt::layout::Command, value: u64, what: &'static str) -> Result<()> {
        let mut a = Args::new();
        a.u32(self.handle).u64(value);
        if unsafe { raw::call(c, &a, 1) }.bool() {
            Ok(())
        } else {
            Err(Error::Refused(what))
        }
    }

    pub fn add(self, _: &Game<'_>, item: Item) -> Result<()> {
        self.edit(&cmd::OUTFIT_ADD_ITEM, item.slot(), "the game has no such item, or it doesn't fit")
    }

    pub fn remove(self, _: &Game<'_>, hash: u32) -> Result<()> {
        self.edit(&cmd::OUTFIT_REMOVE_ITEM, hash as u64, "the outfit has no such item")
    }

    pub fn set_variant(self, _: &Game<'_>, item: Item) -> Result<()> {
        self.edit(&cmd::OUTFIT_SET_ITEM_VARIANT, item.slot(), "the outfit has no such item or variant")
    }

    fn request_id(self) -> [u64; 2] {
        let mut a = Args::new();
        a.u32(self.handle);
        let r = unsafe { raw::call(&cmd::OUTFIT_REQUEST_ID, &a, 2) };
        [r.0[0], r.0[1] & 0xFFFF_FFFF]
    }

    fn is_loaded(self) -> bool {
        let id = self.request_id();
        let mut a = Args::new();
        a.u64(id[0]).u64(id[1]);
        unsafe { raw::call(&cmd::OUTFIT_REQUEST_IS_LOADED, &a, 1) }.bool()
    }

    pub fn apply(
        self,
        g: &Game<'_>,
        ped: &Ped<'_>,
        done: impl FnOnce(&Game<'_>, Result<()>) -> Result<()> + 'static,
    ) -> Result<()> {
        let target = ped_handle(ped)?;
        let items = self.items(g);
        if items.is_empty() {
            return Err(Error::InvalidArgument("the outfit is empty"));
        }
        let copy = Outfit::new(g)?;
        for &i in &items {
            if let Err(e) = copy.add(g, i) {
                copy.release(g);
                return Err(e);
            }
        }
        if !unsafe { palmetto_rt::engine::outfit_request(copy.handle) } {
            copy.release(g);
            return Err(Error::Refused("the game won't stream the outfit"));
        }
        let finish = move |g: &Game<'_>, r: Result<()>| {
            copy.release(g);
            done(g, r)
        };
        g.when(APPLY_TIMEOUT_MS, move |_| copy.is_loaded(), move |g, loaded| {
            if !loaded {
                return finish(g, Err(Error::Refused("the outfit didn't stream in in time")));
            }
            let id = copy.request_id();
            let mut a = Args::new();
            a.handle(target).u64(id[0]).u64(id[1]).bool(false);
            if !unsafe { raw::call(&cmd::PED_APPLY_OUTFIT_REQUEST, &a, 1) }.bool() {
                return finish(g, Err(Error::EntityGone));
            }
            let mut want = items;
            want.sort_unstable_by_key(|i| i.hash);
            g.when(APPLY_TIMEOUT_MS, move |g| wears_exactly(g, target, &want), move |g, dressed| {
                finish(g, if dressed { Ok(()) } else { Err(Error::Refused("the ped didn't change in time")) })
            });
            Ok(())
        });
        Ok(())
    }

    pub fn release(self, _: &Game<'_>) {
        let mut a = Args::new();
        a.u32(self.handle);
        unsafe { raw::call(&cmd::OUTFIT_RELEASE, &a, 0) };
    }
}

fn wears_exactly(g: &Game<'_>, h: ScriptHandle, want: &[Item]) -> bool {
    let Some(p) = g.ped_from_handle(h) else { return false };
    let Ok(now) = Outfit::of(g, &p) else { return false };
    let mut have = now.items(g);
    now.release(g);
    have.sort_unstable_by_key(|i| i.hash);
    have == want
}

impl Ped<'_> {
    pub fn is_wearing(&self, hash: u32) -> Result<bool> {
        let mut a = Args::new();
        a.handle(ped_handle(self)?).u32(hash);
        Ok(unsafe { raw::call(&cmd::PED_IS_WEARING, &a, 1) }.bool())
    }

    pub fn take_off(&self, hash: u32) -> Result<()> {
        let mut a = Args::new();
        a.handle(ped_handle(self)?).u32(hash);
        unsafe { raw::call(&cmd::PED_STRIP_ITEM, &a, 0) };
        Ok(())
    }
}
