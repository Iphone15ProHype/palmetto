#![no_std]

extern crate alloc;

use palmetto::{Game, Key, Mod};

palmetto::register!(register);

fn apply(g: &Game<'_>, enabled: bool) -> palmetto::Result<()> {
    g.player()?.set_weapon_slot_limit(enabled)?;
    g.notify(if enabled { "Weapon slot limit: on" } else { "Weapon slot limit: off (carry everything)" })
}

fn register(m: &mut Mod) {
    m.author("Palmetto").description("Carry any number of weapons of a kind");
    let start_unlimited = m.setting_bool("start_unlimited").unwrap_or(true);

    m.on_start(move |g| if start_unlimited { apply(g, false) } else { Ok(()) });

    m.action("toggle", Key::F10, |g| {
        let on = g.player()?.weapon_slot_limit()?;
        apply(g, !on)
    });
}
