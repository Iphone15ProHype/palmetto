#![no_std]

extern crate alloc;

use alloc::format;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use palmetto::controls;
use palmetto::{Game, Key, Mod, Weapon};

type Loadout = Vec<(Weapon, u32)>;

palmetto::register!(register);

fn say(g: &Game<'_>, text: &str) -> palmetto::Result<()> {
    palmetto::log!("{text}");
    g.notify(text)
}

fn register(m: &mut Mod) {
    m.author("Palmetto").description("Save, restore and refill weapon loadouts");
    let slots: Rc<RefCell<[Loadout; 2]>> = Rc::new(RefCell::new([Vec::new(), Vec::new()]));

    let s = slots.clone();
    m.action("save", Key::F5, move |g| {
        let slot = slot(g);
        let me = g.player()?;
        let mut kit = Loadout::new();
        for w in g.weapons() {
            if w.weapon != palmetto::weapons::HANDS && me.has_weapon(w.weapon)? {
                kit.push((w.weapon, me.ammo(w.weapon).unwrap_or(0)));
            }
        }
        let n = kit.len();
        s.borrow_mut()[slot] = kit;
        say(g, &format!("Loadout {}: saved {n} weapons", slot + 1))
    });

    let s = slots.clone();
    m.action("restore", Key::F6, move |g| {
        let slot = slot(g);
        let kit = s.borrow()[slot].clone();
        if kit.is_empty() {
            return say(g, &format!("Loadout {} is empty (F5 saves)", slot + 1));
        }
        g.player()?.remove_all_weapons()?;
        let (k1, k2) = (kit.clone(), kit.clone());
        g.sequence("restore loadout")
            .until(3000, |g| g.player().is_ok_and(|p| g.weapons().iter().all(|w| w.weapon == palmetto::weapons::HANDS || p.has_weapon(w.weapon) == Ok(false))))
            .then(move |g| {
                let me = g.player()?;
                for &(w, _) in &k1 {
                    me.give_weapon(w, 1)?;
                }
                Ok(())
            })
            .until(3000, move |g| g.player().is_ok_and(|p| k2.iter().all(|&(w, _)| p.has_weapon(w) == Ok(true))))
            .then(move |g| {
                let me = g.player()?;
                for &(w, ammo) in &kit {
                    if me.ammo_type(w).is_ok_and(|t| t.is_some()) {
                        me.set_ammo(w, ammo)?;
                    }
                }
                say(g, &format!("Loadout {} restored", slot + 1))
            })
            .start();
        Ok(())
    });

    m.action("refill", Key::F7, |g| {
        let me = g.player()?;
        let mut n = 0;
        for w in g.weapons() {
            let w = w.weapon;
            if !me.has_weapon(w)? {
                continue;
            }
            if let (Ok(max), Ok(Some(_))) = (me.max_ammo(w), me.ammo_type(w)) {
                me.set_ammo(w, max)?;
                n += 1;
            }
        }
        if let Some(w) = me.weapon_in_hand()? {
            me.fill_clip(w)?;
        }
        say(g, &format!("Refilled {n} weapons"))
    });

    m.action("strip", Key::F8, |g| {
        let n = g.player()?.remove_all_weapons()?;
        say(g, &format!("Took {n} weapons away"))
    });
}

fn slot(g: &Game<'_>) -> usize {
    controls::pressed(g, controls::AIM) as usize
}
