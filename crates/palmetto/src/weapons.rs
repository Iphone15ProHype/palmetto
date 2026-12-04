use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::engine;
use palmetto_rt::layout::game::{self as cmd, inventory as inv};

use crate::{Error, Ped, Result, Weapon};

pub const UNARMED: Weapon = Weapon::from_hash(0xA271_9263);

pub const HANDS: Weapon = Weapon::from_hash(0x5595_784F);

const REMOVE_REASON: u32 = cmd::AMMO_SET_REASONS[0];

fn item(ped: usize, w: Weapon) -> Result<usize> {
    unsafe {
        let inventory = engine::inventory(ped);
        if inventory == 0 {
            return Err(Error::NoInventory);
        }
        match engine::find_item(inventory, w.hash()) {
            0 => Err(Error::NotFound),
            item => Ok(item),
        }
    }
}

fn item_ref(ped: usize, w: Weapon) -> Result<[u32; 4]> {
    let item = item(ped, w)?;
    unsafe {
        let k0 = engine::rd::<u64>(item + inv::ITEM_KEY);
        let k1 = engine::rd::<u64>(item + inv::ITEM_KEY + 8);
        Ok([(k0 >> 32) as u32, k0 as u32, (k1 >> 32) as u32, k1 as u32])
    }
}

impl Ped<'_> {
    pub fn weapon_in_hand(&self) -> Result<Option<Weapon>> {
        let h = self.handle()?;
        let mut out = 0u32;
        let mut a = Args::new();
        a.handle(h).ptr(&mut out).i32(0).bool(false);
        let ok = unsafe { raw::call(&cmd::GET_CURRENT_PED_WEAPON, &a, 1) }.bool();
        Ok((ok && out != 0 && out != UNARMED.hash() && out != HANDS.hash() && self.is_armed()?).then(|| Weapon::from_hash(out)))
    }

    pub fn is_armed(&self) -> Result<bool> {
        let mut a = Args::new();
        a.handle(self.handle()?).u32(7);
        Ok(unsafe { raw::call(&cmd::IS_PED_ARMED, &a, 1) }.bool())
    }

    pub fn has_weapon(&self, weapon: Weapon) -> Result<bool> {
        match item(self.live()?, weapon) {
            Ok(_) => Ok(true),
            Err(Error::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn select_weapon(&self, weapon: Weapon) -> Result<()> {
        let ped = self.live()?;
        let item = item(ped, weapon)?;
        unsafe {
            if engine::weapons_enabled(ped) == Some(false) {
                engine::enable_weapons(ped);
            }
            engine::draw_item(ped, item);
        }
        Ok(())
    }

    pub fn holster_weapon(&self) -> Result<()> {
        self.select_weapon(HANDS)
    }

    pub fn drop_weapon(&self) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.handle()?).bool(false).bool(false);
        unsafe { raw::call(&cmd::DROP_PED_WEAPON, &a, 0) };
        Ok(())
    }

    pub fn remove_weapon(&self, weapon: Weapon) -> Result<()> {
        let ped = self.live()?;
        item(ped, weapon)?;
        unsafe {
            let inventory = engine::inventory(ped);
            for item in engine::find_items(inventory, weapon.hash()) {
                if !engine::remove_item(inventory, item, REMOVE_REASON) {
                    return Err(Error::Refused("the inventory did not take the removal"));
                }
            }
        }
        Ok(())
    }

    pub fn remove_all_weapons(&self) -> Result<u32> {
        let ped = self.live()?;
        let inventory = unsafe { engine::inventory(ped) };
        if inventory == 0 {
            return Err(Error::NoInventory);
        }
        let mut n = 0;
        for w in engine::weapon_items() {
            if w.hash == HANDS.hash() {
                continue;
            }
            let items = unsafe { engine::find_items(inventory, w.hash) };
            if !items.is_empty() {
                for item in items {
                    unsafe { engine::remove_item(inventory, item, REMOVE_REASON) };
                }
                n += 1;
            }
        }
        Ok(n)
    }

    pub fn ammo(&self, weapon: Weapon) -> Result<u32> {
        let key = item_ref(self.live()?, weapon)?;
        let mut a = Args::new();
        a.handle(self.handle()?).ptr(key.as_ptr());
        Ok(unsafe { raw::call(&cmd::GET_AMMO_IN_PED_WEAPON, &a, 1) }.i32().max(0) as u32)
    }

    pub fn max_ammo(&self, weapon: Weapon) -> Result<u32> {
        let mut out = 0i32;
        let mut a = Args::new();
        a.handle(self.handle()?).ptr(&mut out).u32(weapon.hash());
        if !unsafe { raw::call(&cmd::GET_MAX_AMMO, &a, 1) }.bool() {
            return Err(Error::UnknownWeapon);
        }
        Ok(out.max(0) as u32)
    }

    pub fn ammo_type(&self, weapon: Weapon) -> Result<Option<u32>> {
        let key = item_ref(self.live()?, weapon)?;
        let mut a = Args::new();
        a.handle(self.handle()?).ptr(key.as_ptr());
        let t = unsafe { raw::call(&cmd::GET_PED_AMMO_TYPE_FROM_WEAPON, &a, 1) }.u32();
        Ok((t != 0).then_some(t))
    }

    pub fn set_ammo(&self, weapon: Weapon, rounds: u32) -> Result<()> {
        let have = self.ammo(weapon)?;
        let t = self.ammo_type(weapon)?.ok_or(Error::Refused("the weapon uses no ammo"))?;
        if rounds > have {
            let ped = self.live()?;
            if !unsafe { engine::add_items(engine::inventory(ped), t, rounds - have, inv::REASON_PICKUP) } {
                return Err(Error::Refused("the inventory did not take the ammo"));
            }
            return Ok(());
        }
        let mut a = Args::new();
        a.handle(self.handle()?).u32(t).i32(rounds as i32).u32(cmd::AMMO_SET_REASONS[0]);
        unsafe { raw::call(&cmd::SET_PED_AMMO_BY_TYPE, &a, 0) };
        Ok(())
    }

    pub fn clip(&self, weapon: Weapon) -> Result<u32> {
        let key = item_ref(self.live()?, weapon)?;
        self.clip_of(key.as_ptr())
    }

    pub fn clip_in_hand(&self) -> Result<u32> {
        self.clip_of(core::ptr::null())
    }

    fn clip_of(&self, key: *const u32) -> Result<u32> {
        let mut out = 0i32;
        let mut a = Args::new();
        a.handle(self.handle()?).ptr(&mut out).ptr(key);
        let ok = unsafe { raw::call(&cmd::GET_AMMO_IN_CLIP, &a, 1) }.bool();
        Ok(if ok { out.max(0) as u32 } else { 0 })
    }

    pub fn set_clip(&self, weapon: Weapon, rounds: u32) -> Result<()> {
        let key = item_ref(self.live()?, weapon)?;
        let mut a = Args::new();
        a.handle(self.handle()?).ptr(key.as_ptr()).i32(rounds.min(i32::MAX as u32) as i32);
        unsafe { raw::call(&cmd::SET_AMMO_IN_CLIP, &a, 1) };
        Ok(())
    }

    pub fn fill_clip(&self, weapon: Weapon) -> Result<()> {
        let key = item_ref(self.live()?, weapon)?;
        let mut a = Args::new();
        a.handle(self.handle()?).ptr(key.as_ptr());
        unsafe { raw::call(&cmd::FILL_CLIP, &a, 1) };
        Ok(())
    }
}
