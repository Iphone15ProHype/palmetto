use core::fmt;

use palmetto_rt::hash::joaat;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Model(u64);

impl Model {
    pub const fn from_hash(hash: u64) -> Self {
        Self(hash)
    }
    pub const fn hash(self) -> u64 {
        self.0
    }
}

impl fmt::Display for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "model {:#018x}", self.0)
    }
}

pub mod vehicle {
    use super::Model;

    pub const CHEAT_TABLE: [Model; 8] = {
        let h = palmetto_rt::layout::game::CHEAT_VEHICLES;
        [
            Model::from_hash(h[0]),
            Model::from_hash(h[1]),
            Model::from_hash(h[2]),
            Model::from_hash(h[3]),
            Model::from_hash(h[4]),
            Model::from_hash(h[5]),
            Model::from_hash(h[6]),
            Model::from_hash(h[7]),
        ]
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Weapon(u32);

impl Weapon {
    pub const fn from_name(name: &str) -> Self {
        Self(joaat(name))
    }
    pub const fn from_hash(hash: u32) -> Self {
        Self(hash)
    }
    pub const fn hash(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Weapon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "weapon {:#010x}", self.0)
    }
}

#[macro_export]
macro_rules! weapon {
    ($name:literal) => {{
        const W: $crate::Weapon = $crate::Weapon::from_name($name);
        W
    }};
}

#[macro_export]
macro_rules! vehicle {
    ($hash:literal) => {{
        const M: $crate::Model = $crate::Model::from_hash($hash);
        M
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_names_hash_at_compile_time() {
        assert_eq!(crate::weapon!("WEAPON_PISTOL"), Weapon::from_hash(0x1B06_D571));
        assert_eq!(Weapon::from_name("weapon_pistol").hash(), 0x1B06_D571);
        assert_eq!(crate::vehicle!(0xABCD_u64).hash(), 0xABCD);
        assert_eq!(Model::from_hash(1).to_string(), "model 0x0000000000000001");
        assert_eq!(vehicle::CHEAT_TABLE[0].hash(), 0x1D27_91CE_E56C_976B);
        assert_eq!(vehicle::CHEAT_TABLE[7].hash(), 0x10D3_23D5_55AC_74DB);
    }
}
