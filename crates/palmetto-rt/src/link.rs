use core::ptr::{addr_of, read_volatile};
use core::sync::atomic::{AtomicPtr, Ordering};

use palmetto_layout::{Imp, Link, CONFIG_SIZE, LINK_MAGIC};

static LINK: AtomicPtr<Link> = AtomicPtr::new(core::ptr::null_mut());

pub unsafe fn install(link: *const Link) {
    LINK.store(link as *mut Link, Ordering::Release);
}

fn block() -> *const Link {
    LINK.load(Ordering::Acquire)
}

pub fn raw() -> *const Link {
    block()
}

pub fn is_linked() -> bool {
    let l = block();
    !l.is_null() && unsafe { read_volatile(addr_of!((*l).magic)) == LINK_MAGIC && read_volatile(addr_of!((*l).linked)) != 0 }
}

pub fn game_base() -> usize {
    unsafe { read_volatile(addr_of!((*block()).game_base)) as usize }
}

pub fn game_addr(rva: u32) -> usize {
    game_base() + rva as usize
}

pub fn game_timestamp() -> u32 {
    unsafe { read_volatile(addr_of!((*block()).game_timestamp)) }
}

pub fn slot() -> (u16, u16) {
    palmetto_layout::Link::slot(unsafe { read_volatile(addr_of!((*block()).mods)) })
}

pub fn config_text() -> &'static [u8] {
    let cfg: &'static [u8; CONFIG_SIZE] = unsafe { &*addr_of!((*block()).config) };
    let n = cfg.iter().position(|&b| b == 0).unwrap_or(cfg.len());
    &cfg[..n]
}

#[inline]
pub(crate) fn import(i: Imp) -> usize {
    unsafe {
        let slot = read_volatile(addr_of!((*block()).imports[i as usize])) as *const usize;
        read_volatile(slot)
    }
}

pub fn optional_import(func: &str) -> Option<usize> {
    if !is_linked() {
        return None;
    }
    let slot = palmetto_layout::game::optional_imports(game_timestamp()).iter().find(|s| s.name == func)?;
    let f = unsafe { read_volatile(game_addr(slot.rva) as *const usize) };
    (f != 0).then_some(f)
}
