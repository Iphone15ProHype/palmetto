use palmetto_rt::command::{self as raw, Args, Handle};
use palmetto_rt::engine;
use palmetto_rt::layout::game::{self as g, damage};
use palmetto_rt::layout::Command;

use crate::{Error, Ped, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathState {
    Alive,
    Downed,
    Dying,
    Dead,
    Other(u8),
}

impl DeathState {
    pub fn from_raw(v: u32) -> Self {
        match v {
            0 => Self::Alive,
            4 => Self::Downed,
            5 => Self::Dying,
            6 => Self::Dead,
            v => Self::Other(v as u8),
        }
    }

    pub fn is_dead(self) -> bool {
        matches!(self, Self::Dying | Self::Dead)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DamageType(u8);

impl DamageType {
    pub const COUNT: usize = damage::TYPES;

    pub const BLEEDING: Self = Self(0);
    pub const OBJECT: Self = Self(1);
    pub const MELEE: Self = Self(2);
    pub const BULLET: Self = Self(4);
    pub const EXPLOSION: Self = Self(7);
    pub const FIRE: Self = Self(8);
    pub const FALL: Self = Self(10);
    pub const DROWNING: Self = Self(11);
    pub const ELECTRIC: Self = Self(12);
    pub const VEHICLE: Self = Self(17);

    pub const fn new(index: u8) -> Option<Self> {
        if (index as usize) < damage::TYPES {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn from_index(index: u8) -> Self {
        match Self::new(index) {
            Some(t) => t,
            None => panic!("damage type out of range"),
        }
    }

    pub const fn index(self) -> u8 {
        self.0
    }

    pub fn all() -> impl Iterator<Item = DamageType> {
        (0..damage::TYPES as u8).map(DamageType)
    }
}

pub const MAX_HEALTH_LIMIT: i32 = 100_000;
pub const CONFIG_FLAG_MAX: u32 = 0x45B;
pub const COMBAT_ATTRIBUTE_MAX: u32 = 0xA2;

fn call(c: &Command, a: &Args, slots: u32) -> raw::Results {
    unsafe { raw::call(c, a, slots) }
}

impl Ped<'_> {
    fn h(&self) -> Result<Handle> {
        self.handle()
    }

    pub fn health(&self) -> Result<i32> {
        let mut a = Args::new();
        a.handle(self.h()?);
        Ok(call(&g::GET_ENTITY_HEALTH, &a, 1).i32())
    }

    pub fn max_health(&self) -> Result<i32> {
        let mut a = Args::new();
        a.handle(self.h()?);
        Ok(call(&g::GET_PED_MAX_HEALTH, &a, 1).i32())
    }

    pub fn set_health(&self, health: i32) -> Result<()> {
        if health < 0 {
            return Err(Error::InvalidArgument("health can't be negative"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).i32(health).handle(Handle::NONE).bool(false).bool(false);
        call(&g::SET_ENTITY_HEALTH, &a, 0);
        Ok(())
    }

    pub fn set_max_health(&self, max: i32) -> Result<i32> {
        if !(1..=MAX_HEALTH_LIMIT).contains(&max) {
            return Err(Error::InvalidArgument("max health is 1 to 100000"));
        }
        let ped = self.live()?;
        let health = self.health()?;
        let target = max as f32;
        unsafe {
            let ratio = engine::health_values(ped)
                .filter(|v| v.max > 0.0 && v.base_max > 0.0)
                .map_or(1.0, |v| v.base_max / v.max);
            let base = target * ratio;
            if base.is_finite() && base > 0.0 {
                engine::set_base_max_health(ped, base);
            }
            for _ in 0..8 {
                let Some(v) = engine::health_values(ped) else { break };
                let off = v.max - target;
                if v.max <= 0.0 || v.base_max <= 0.0 || off.abs() < 0.001 || off <= -1.0 {
                    break;
                }
                engine::set_base_max_health(ped, v.base_max * target / v.max);
            }
        }
        let got = self.max_health()?;
        if self.health()? != health.min(got) {
            self.set_health(health.min(got))?;
        }
        Ok(got)
    }

    pub fn death_state(&self) -> Result<DeathState> {
        let mut a = Args::new();
        a.handle(self.h()?);
        Ok(DeathState::from_raw(call(&g::GET_PED_DEATH_STATE, &a, 1).u32()))
    }

    pub fn damage(&self, amount: i32) -> Result<()> {
        if amount <= 0 {
            return Err(Error::InvalidArgument("damage must be positive"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).i32(amount).i32(-1).handle(Handle::NONE).bool(false).u32(0);
        call(&g::APPLY_DAMAGE_TO_PED, &a, 0);
        Ok(())
    }

    pub fn kill(&self) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.h()?).i32(0).handle(Handle::NONE).bool(false).bool(true);
        call(&g::SET_ENTITY_HEALTH, &a, 0);
        if self.death_state()? == DeathState::Alive && self.health()? > 0 {
            return Err(Error::Refused("the ped is protected against damage"));
        }
        Ok(())
    }

    pub fn resurrect(&self) -> Result<()> {
        if !self.death_state()?.is_dead() {
            return Err(Error::Refused("the ped isn't dead"));
        }
        let mut a = Args::new();
        a.handle(self.h()?);
        call(&g::RESURRECT_PED, &a, 0);
        Ok(())
    }

    pub fn config_flag(&self, flag: u32) -> Result<bool> {
        if flag > CONFIG_FLAG_MAX {
            return Err(Error::InvalidArgument("config flag out of range"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).u32(flag);
        Ok(call(&g::GET_PED_CONFIG_FLAG, &a, 1).bool())
    }

    pub fn state_words(&self) -> Result<alloc::vec::Vec<(&'static str, usize, u32)>> {
        let ped = self.live()?;
        let mut out = alloc::vec::Vec::new();
        for (name, base, len) in unsafe { engine::ped_state_blocks(ped) } {
            if base == 0 {
                continue;
            }
            for off in (0..len).step_by(4) {
                out.push((name, off, unsafe { core::ptr::read_volatile((base + off) as *const u32) }));
            }
        }
        Ok(out)
    }

    pub fn set_config_flag(&self, flag: u32, on: bool) -> Result<bool> {
        if flag > CONFIG_FLAG_MAX {
            return Err(Error::InvalidArgument("config flag out of range"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).u32(flag).bool(on);
        call(&g::SET_PED_CONFIG_FLAG, &a, 0);
        Ok(self.config_flag(flag)? == on)
    }

    pub fn set_combat_attribute(&self, attribute: u32, on: bool) -> Result<()> {
        if attribute > COMBAT_ATTRIBUTE_MAX {
            return Err(Error::InvalidArgument("combat attribute out of range"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).u32(attribute).bool(on);
        call(&g::SET_PED_COMBAT_ATTRIBUTES, &a, 0);
        Ok(())
    }

    pub fn combat_attribute(&self, attribute: u32) -> Result<bool> {
        if attribute > COMBAT_ATTRIBUTE_MAX {
            return Err(Error::InvalidArgument("combat attribute out of range"));
        }
        let ped = self.live()?;
        Ok(unsafe { engine::combat_attributes(ped) }.is_some_and(|w| w[(attribute >> 5) as usize] & (1 << (attribute & 31)) != 0))
    }

    pub fn set_accuracy(&self, percent: u32) -> Result<()> {
        if percent > 100 {
            return Err(Error::InvalidArgument("accuracy is 0 to 100"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).u32(percent);
        call(&g::SET_PED_ACCURACY, &a, 0);
        Ok(())
    }

    pub fn set_can_ragdoll(&self, can: bool) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.h()?).bool(can);
        call(&g::SET_PED_CAN_RAGDOLL, &a, 0);
        Ok(())
    }

    pub fn can_ragdoll(&self) -> Result<bool> {
        let ped = self.live()?;
        Ok(!unsafe { engine::ragdoll_blocked(ped) }.unwrap_or(false))
    }

    pub fn damage_multiplier(&self, kind: DamageType) -> Result<f32> {
        let ped = self.live()?;
        Ok(unsafe { engine::damage_multipliers(ped) }.map_or(1.0, |m| m[kind.0 as usize]))
    }

    pub fn set_damage_multiplier(&self, kind: DamageType, multiplier: f32) -> Result<()> {
        if !multiplier.is_finite() || multiplier < 0.0 {
            return Err(Error::InvalidArgument("multiplier must be finite and not negative"));
        }
        let mut a = Args::new();
        a.handle(self.h()?).u32(kind.0 as u32).f32(multiplier);
        call(&g::SET_PED_DAMAGE_TYPE_MULTIPLIER, &a, 0);
        Ok(())
    }

    pub fn set_proof(&self, kind: DamageType, on: bool) -> Result<()> {
        self.set_damage_multiplier(kind, if on { 0.0 } else { 1.0 })
    }

    pub fn is_proof(&self, kind: DamageType) -> Result<bool> {
        Ok(self.damage_multiplier(kind)?.abs() < 1e-6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn death_states() {
        assert_eq!(DeathState::from_raw(0), DeathState::Alive);
        assert_eq!(DeathState::from_raw(4), DeathState::Downed);
        assert!(DeathState::from_raw(5).is_dead() && DeathState::from_raw(6).is_dead());
        assert!(!DeathState::Downed.is_dead());
        assert_eq!(DeathState::from_raw(3), DeathState::Other(3));
    }

    #[test]
    fn damage_types() {
        assert_eq!(DamageType::new(18).map(DamageType::index), Some(18));
        assert_eq!(DamageType::new(19), None);
        assert_eq!(DamageType::all().count(), DamageType::COUNT);
        for k in [DamageType::MELEE, DamageType::BULLET, DamageType::EXPLOSION, DamageType::FIRE, DamageType::FALL, DamageType::VEHICLE] {
            assert!((k.index() as usize) < DamageType::COUNT);
        }
    }
}
