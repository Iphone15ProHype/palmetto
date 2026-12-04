use alloc::vec::Vec;

use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::engine;
use palmetto_rt::layout::game as g;

use crate::{Error, Result, Vehicle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehiclePart {
    pub hash: u32,
    pub on: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleCustomItem {
    pub hash: u32,
    pub slot: u32,
    pub installed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wheel {
    FrontLeft,
    FrontRight,
    MidLeft,
    MidRight,
    RearLeft,
    RearRight,
}

impl Wheel {
    pub const ALL: [Wheel; 6] = [
        Wheel::FrontLeft,
        Wheel::FrontRight,
        Wheel::MidLeft,
        Wheel::MidRight,
        Wheel::RearLeft,
        Wheel::RearRight,
    ];

    pub fn index(self) -> u32 {
        match self {
            Wheel::FrontLeft => 0,
            Wheel::FrontRight => 1,
            Wheel::MidLeft => 2,
            Wheel::MidRight => 3,
            Wheel::RearLeft => 4,
            Wheel::RearRight => 5,
        }
    }

    pub fn from_index(i: u32) -> Option<Wheel> {
        match i {
            0 => Some(Wheel::FrontLeft),
            1 => Some(Wheel::FrontRight),
            2 => Some(Wheel::MidLeft),
            3 => Some(Wheel::MidRight),
            4 => Some(Wheel::RearLeft),
            5 => Some(Wheel::RearRight),
            _ => None,
        }
    }
}

impl Vehicle<'_> {
    pub fn set_tint(&self, r: u8, g_: u8, b: u8) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(r as u32).u32(g_ as u32).u32(b as u32);
        unsafe { raw::call(&g::SET_VEHICLE_TINT_RGB, &a, 0) };
        Ok(())
    }

    pub fn tint(&self) -> Result<(u8, u8, u8)> {
        let v = self.live()?;
        let c = unsafe { engine::vehicle_tint(v) }.ok_or(Error::NotFound)?;
        let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        Ok((q(c[0]), q(c[1]), q(c[2])))
    }

    pub fn parts(&self) -> Result<Vec<VehiclePart>> {
        let v = self.live()?;
        let hashes = unsafe { engine::vehicle_parts(v) };
        hashes.into_iter().map(|hash| Ok(VehiclePart { hash, on: self.part_state(hash)? })).collect()
    }

    pub fn part_state(&self, hash: u32) -> Result<bool> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(hash);
        Ok(unsafe { raw::call(&g::GET_VEHICLE_PART_STATE, &a, 1) }.bool())
    }

    pub fn custom_items(&self) -> Result<Vec<VehicleCustomItem>> {
        let v = self.live()?;
        let allowed = unsafe { engine::vehicle_custom_items(v) };
        let installed = unsafe { engine::vehicle_installed_custom_items(v) };
        Ok(allowed
            .into_iter()
            .map(|(hash, slot)| VehicleCustomItem {
                hash,
                slot,
                installed: installed.contains(&hash),
            })
            .collect())
    }

    pub fn has_custom_item(&self, hash: u32) -> Result<bool> {
        let v = self.live()?;
        Ok(unsafe { engine::vehicle_installed_custom_items(v) }.contains(&hash))
    }

    pub fn add_custom_item(&self, hash: u32) -> Result<()> {
        let v = self.live()?;
        if !unsafe { engine::has_vehicle_appearance(v) } {
            return Err(Error::NotFound);
        }
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(hash);
        unsafe { raw::call(&g::ADD_VEHICLE_CUSTOM_ITEM, &a, 0) };
        Ok(())
    }

    pub fn remove_custom_item(&self, hash: u32) -> Result<()> {
        let v = self.live()?;
        if !unsafe { engine::has_vehicle_appearance(v) } {
            return Err(Error::NotFound);
        }
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(hash);
        unsafe { raw::call(&g::REMOVE_VEHICLE_CUSTOM_ITEM, &a, 0) };
        Ok(())
    }

    pub fn is_tyre_burst(&self, wheel: Wheel, on_rim: bool) -> Result<bool> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(wheel.index()).bool(on_rim);
        Ok(unsafe { raw::call(&g::IS_VEHICLE_TYRE_BURST, &a, 1) }.bool())
    }

    pub fn burst_tyre(&self, wheel: Wheel, on_rim: bool, damage: f32) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(wheel.index()).bool(on_rim).f32(damage);
        unsafe { raw::call(&g::SET_VEHICLE_TYRE_BURST, &a, 0) };
        Ok(())
    }

    pub fn fix_tyre(&self, wheel: Wheel) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?).u32(wheel.index());
        unsafe { raw::call(&g::SET_VEHICLE_TYRE_FIXED, &a, 0) };
        Ok(())
    }

    pub fn tyres_can_burst(&self) -> Result<bool> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?);
        Ok(unsafe { raw::call(&g::GET_VEHICLE_TYRES_CAN_BURST, &a, 1) }.bool())
    }

    pub fn set_tyres_can_burst(&self, can_burst: bool) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.entity().handle()?).bool(can_burst);
        unsafe { raw::call(&g::SET_VEHICLE_TYRES_CAN_BURST, &a, 0) };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Wheel;

    #[test]
    fn wheel_indices() {
        for (i, &w) in Wheel::ALL.iter().enumerate() {
            assert_eq!(w.index(), i as u32);
            assert_eq!(Wheel::from_index(i as u32), Some(w));
        }
        assert_eq!(Wheel::from_index(6), None);
    }
}
