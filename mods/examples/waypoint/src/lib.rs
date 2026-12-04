#![no_std]

extern crate alloc;

use alloc::rc::Rc;
use core::cell::Cell;

use palmetto::{Error, Key, Mod, Vec3};

palmetto::register!(register);

fn register(m: &mut Mod) {
    let saved: Rc<Cell<Option<(Vec3, f32)>>> = Rc::new(Cell::new(None));

    let slot = saved.clone();
    m.action("save_waypoint", Key::F10, move |g| {
        let me = g.player()?;
        let (p, h) = (me.position()?, me.heading()?);
        slot.set(Some((p, h)));
        palmetto::log!("waypoint saved at ({:.1}, {:.1}, {:.1})", p.x, p.y, p.z);
        Ok(())
    });

    m.action("go_waypoint", Key::F11, move |g| {
        let (p, h) = saved.get().ok_or(Error::InvalidArgument("no waypoint saved yet (press F10 first)"))?;
        let me = g.player()?;
        me.teleport(p)?;
        me.set_heading(h)?;
        palmetto::log!("back at the waypoint ({:.1}, {:.1}, {:.1})", p.x, p.y, p.z);
        Ok(())
    });
}
