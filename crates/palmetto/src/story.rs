use palmetto_rt::command::Args;

use crate::{Error, Game, Result};

mod native {
    pub const GET_RELATIONSHIP_TIER: u64 = 0x079C_C8AC_D422_F8FD;
    pub const SET_RELATIONSHIP_TIER: u64 = 0x3F29_BC09_7139_E9E0;
    pub const IS_RELATIONSHIP_BROKEN: u64 = 0xD91F_18C8_268D_CF73;
    pub const IS_RELATIONSHIP_LOCKED: u64 = 0x7FDE_211B_F54D_8DD8;

    pub const GET_TEMPERAMENT_TIER: u64 = 0x6FD0_83FF_CF8D_1155;
    pub const GET_TEMPERAMENT_SCORE: u64 = 0xDBC5_FD94_E329_B1B7;
    pub const SET_TEMPERAMENT_SCORE: u64 = 0x4FA3_A918_D3A6_2600;
    pub const SET_IRREDEEMABLE_STATE: u64 = 0xB99B_A0E3_611E_FFBB;
}

const PROTAGONIST_CANDIDATES: [[u32; 2]; 2] = [
    [0x072B_3FF4, 0x257E_5BAC],
    [0xD058_819F, 0x2FE5_AF54],
];

const TIER_NOT_FOUND: u32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelationshipLevel {
    RunningOnEmpty = 1,
    NotSoHot = 2,
    CrazyInLove = 3,
    HotTogether = 4,
}

impl RelationshipLevel {
    pub const ALL: [Self; 4] = [
        Self::RunningOnEmpty,
        Self::NotSoHot,
        Self::CrazyInLove,
        Self::HotTogether,
    ];

    pub const fn from_level(level: u32) -> Option<Self> {
        match level {
            1 => Some(Self::RunningOnEmpty),
            2 => Some(Self::NotSoHot),
            3 => Some(Self::CrazyInLove),
            4 => Some(Self::HotTogether),
            _ => None,
        }
    }

    const fn from_engine(tier: i32) -> Option<Self> {
        match tier {
            0 => Some(Self::RunningOnEmpty),
            1 => Some(Self::NotSoHot),
            2 => Some(Self::CrazyInLove),
            3 => Some(Self::HotTogether),
            _ => None,
        }
    }

    const fn to_engine(self) -> i32 {
        (self as i32) - 1
    }

    pub const fn level(self) -> u32 {
        self as u32
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::RunningOnEmpty => "1/4 - Running on Empty",
            Self::NotSoHot => "2/4 - Not So Hot",
            Self::CrazyInLove => "3/4 - Crazy in Love",
            Self::HotTogether => "4/4 - Hot Together",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CriminalStatus {
    Psycho = 1,
    Violent = 2,
    Hardened = 3,
    Professional = 4,
}

impl CriminalStatus {
    pub const ALL: [Self; 4] = [
        Self::Psycho,
        Self::Violent,
        Self::Hardened,
        Self::Professional,
    ];

    pub const fn from_level(level: u32) -> Option<Self> {
        match level {
            1 => Some(Self::Psycho),
            2 => Some(Self::Violent),
            3 => Some(Self::Hardened),
            4 => Some(Self::Professional),
            _ => None,
        }
    }

    const fn from_engine(tier: u32) -> Option<Self> {
        match tier {
            2 => Some(Self::Psycho),
            4 => Some(Self::Violent),
            5 => Some(Self::Hardened),
            7 => Some(Self::Professional),
            _ => None,
        }
    }

    const fn to_engine(self) -> u32 {
        match self {
            Self::Psycho => 2,
            Self::Violent => 4,
            Self::Hardened => 5,
            Self::Professional => 7,
        }
    }

    pub const fn level(self) -> u32 {
        self as u32
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Psycho => "1/4 - Psycho",
            Self::Violent => "2/4 - Violent",
            Self::Hardened => "3/4 - Hardened",
            Self::Professional => "4/4 - Professional",
        }
    }
}

fn get_tier(g: &Game<'_>, char_hash: u32) -> Result<u32> {
    let mut a = Args::new();
    a.u32(char_hash);
    let r = unsafe { g.call_by_hash(native::GET_TEMPERAMENT_TIER, &a, 1) }
        .ok_or(Error::NotFound)?;
    Ok(r.u32())
}

fn get_score(g: &Game<'_>, char_hash: u32) -> Result<f32> {
    let mut a = Args::new();
    a.u32(char_hash);
    let r = unsafe { g.call_by_hash(native::GET_TEMPERAMENT_SCORE, &a, 1) }
        .ok_or(Error::NotFound)?;
    Ok(r.f32())
}

fn set_score(g: &Game<'_>, char_hash: u32, score: f32) -> Result<()> {
    let mut a = Args::new();
    a.u32(char_hash).f32(score);
    unsafe { g.call_by_hash(native::SET_TEMPERAMENT_SCORE, &a, 0) }
        .ok_or(Error::NotFound)?;
    Ok(())
}

fn set_irredeemable(g: &Game<'_>, char_hash: u32, state: i32) -> Result<()> {
    let mut a = Args::new();
    a.u32(char_hash).i32(state);
    unsafe { g.call_by_hash(native::SET_IRREDEEMABLE_STATE, &a, 0) }
        .ok_or(Error::NotFound)?;
    Ok(())
}

fn apply_criminal_status_to(g: &Game<'_>, char_hash: u32, target: CriminalStatus) -> Result<bool> {
    let current = get_tier(g, char_hash)?;
    if current == TIER_NOT_FOUND {
        return Ok(false);
    }
    let want = target.to_engine();
    set_irredeemable(g, char_hash, 0)?;
    if current == want {
        return Ok(true);
    }

    let original = get_score(g, char_hash)?;
    let chosen = match target {
        CriminalStatus::Psycho => {
            set_score(g, char_hash, -100.0)?;
            if get_tier(g, char_hash)? == want {
                Some(-100.0)
            } else {
                set_score(g, char_hash, -1000.0)?;
                (get_tier(g, char_hash)? == want).then_some(-1000.0)
            }
        }
        CriminalStatus::Professional => {
            set_score(g, char_hash, 100.0)?;
            if get_tier(g, char_hash)? == want {
                Some(100.0)
            } else {
                set_score(g, char_hash, 1000.0)?;
                (get_tier(g, char_hash)? == want).then_some(1000.0)
            }
        }
        CriminalStatus::Violent | CriminalStatus::Hardened => {
            let mut lo = -1000.0f32;
            let mut hi = 1000.0f32;
            for _ in 0..14 {
                let mid = 0.5 * (lo + hi);
                set_score(g, char_hash, mid)?;
                if get_tier(g, char_hash)? < want {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let band_lo = hi;

            let mut lo = band_lo;
            let mut hi = 1000.0f32;
            for _ in 0..14 {
                let mid = 0.5 * (lo + hi);
                set_score(g, char_hash, mid)?;
                if get_tier(g, char_hash)? <= want {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let band_hi = lo;
            let mid = 0.5 * (band_lo + band_hi);
            set_score(g, char_hash, mid)?;
            (get_tier(g, char_hash)? == want).then_some(mid)
        }
    };

    if chosen.is_none() {
        let _ = set_score(g, char_hash, original);
        return Err(Error::Refused("could not match criminal status tier"));
    }
    Ok(true)
}

impl Game<'_> {
    pub fn relationship_level(&self) -> Result<RelationshipLevel> {
        let r = unsafe { self.call_by_hash(native::GET_RELATIONSHIP_TIER, &Args::new(), 1) }
            .ok_or(Error::NotFound)?;
        RelationshipLevel::from_engine(r.i32())
            .ok_or(Error::Refused("unexpected relationship tier"))
    }

    pub fn is_relationship_locked(&self) -> Result<bool> {
        let r = unsafe { self.call_by_hash(native::IS_RELATIONSHIP_LOCKED, &Args::new(), 1) }
            .ok_or(Error::NotFound)?;
        Ok(r.bool())
    }

    pub fn is_relationship_broken(&self) -> Result<bool> {
        let r = unsafe { self.call_by_hash(native::IS_RELATIONSHIP_BROKEN, &Args::new(), 1) }
            .ok_or(Error::NotFound)?;
        Ok(r.bool())
    }

    pub fn set_relationship_level(&self, level: RelationshipLevel) -> Result<()> {
        let mut a = Args::new();
        a.i32(level.to_engine());
        unsafe { self.call_by_hash(native::SET_RELATIONSHIP_TIER, &a, 0) }
            .ok_or(Error::NotFound)?;
        if self.relationship_level()? != level {
            if self.is_relationship_locked().unwrap_or(false)
                || self.is_relationship_broken().unwrap_or(false)
            {
                return Err(Error::Refused("relationship is locked by the story"));
            }
        }
        Ok(())
    }

    pub fn criminal_status(&self) -> Result<CriminalStatus> {
        for candidates in PROTAGONIST_CANDIDATES {
            for hash in candidates {
                let tier = get_tier(self, hash)?;
                if tier != TIER_NOT_FOUND {
                    return CriminalStatus::from_engine(tier)
                        .ok_or(Error::Refused("unexpected criminal status tier"));
                }
            }
        }
        Err(Error::NotFound)
    }

    pub fn set_criminal_status(&self, status: CriminalStatus) -> Result<()> {
        let mut updated = 0usize;
        for candidates in PROTAGONIST_CANDIDATES {
            for hash in candidates {
                if apply_criminal_status_to(self, hash, status)? {
                    updated += 1;
                    break;
                }
            }
        }
        if updated == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationship_level_round_trip() {
        for (idx, level) in RelationshipLevel::ALL.iter().enumerate() {
            assert_eq!(level.level(), (idx + 1) as u32);
            assert_eq!(RelationshipLevel::from_level(level.level()), Some(*level));
            assert_eq!(RelationshipLevel::from_engine(level.to_engine()), Some(*level));
        }
        assert_eq!(RelationshipLevel::from_level(0), None);
        assert_eq!(RelationshipLevel::from_level(5), None);
        assert_eq!(RelationshipLevel::from_engine(-1), None);
        assert_eq!(RelationshipLevel::from_engine(4), None);
    }

    #[test]
    fn criminal_status_round_trip() {
        for (idx, status) in CriminalStatus::ALL.iter().enumerate() {
            assert_eq!(status.level(), (idx + 1) as u32);
            assert_eq!(CriminalStatus::from_level(status.level()), Some(*status));
            assert_eq!(CriminalStatus::from_engine(status.to_engine()), Some(*status));
        }
        assert_eq!(CriminalStatus::from_level(0), None);
        assert_eq!(CriminalStatus::from_level(5), None);
        assert_eq!(CriminalStatus::from_engine(TIER_NOT_FOUND), None);
    }
}
