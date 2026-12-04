use alloc::vec::Vec;

use palmetto_rt::command::{self as raw, Args};
use palmetto_rt::hash::joaat;
use palmetto_rt::layout::game as cmd;

use crate::{Error, Game, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoundName(pub u32);

impl From<&str> for SoundName {
    fn from(s: &str) -> Self {
        SoundName(joaat(s))
    }
}

impl From<u32> for SoundName {
    fn from(h: u32) -> Self {
        SoundName(h)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RadioStation(pub u32);

impl RadioStation {
    pub fn named(name: &str) -> Self {
        RadioStation(joaat(name))
    }

    pub fn hash(self) -> u32 {
        self.0
    }

    pub fn set_locked(self, _: &Game<'_>, locked: bool) {
        let mut a = Args::new();
        a.u32(self.0);
        let c = if locked { &cmd::LOCK_RADIO_STATION } else { &cmd::UNLOCK_RADIO_STATION };
        unsafe { raw::call(c, &a, 0) };
    }
}

pub fn radio_stations(_: &Game<'_>) -> Vec<RadioStation> {
    let n = unsafe { raw::call(&cmd::UNLOCKED_RADIO_STATION_COUNT, &Args::new(), 1) }.i32();
    (0..n.clamp(0, 255))
        .map(|i| {
            let mut a = Args::new();
            a.i32(i);
            RadioStation(unsafe { raw::call(&cmd::RADIO_STATION_NAME, &a, 1) }.u32())
        })
        .collect()
}

pub fn player_radio_station(_: &Game<'_>) -> Option<RadioStation> {
    let h = unsafe { raw::call(&cmd::PLAYER_RADIO_STATION_NAME, &Args::new(), 1) }.u32();
    (h != 0).then_some(RadioStation(h))
}

pub fn player_radio_station_index(_: &Game<'_>) -> Option<u32> {
    let i = unsafe { raw::call(&cmd::PLAYER_RADIO_STATION_INDEX, &Args::new(), 1) }.i32();
    (0..255).contains(&i).then_some(i as u32)
}

pub fn sound_exists(_: &Game<'_>, set: impl Into<SoundName>, sound: impl Into<SoundName>) -> bool {
    unsafe { palmetto_rt::audio::sound_exists(set.into().0, sound.into().0) }
}

pub fn play_frontend(g: &Game<'_>, set: impl Into<SoundName>, sound: impl Into<SoundName>) -> Result<()> {
    let (set, sound) = (set.into(), sound.into());
    if !sound_exists(g, set, sound) {
        return Err(Error::NotFound);
    }
    unsafe { palmetto_rt::audio::play_frontend(set.0, sound.0) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hash_like_the_game() {
        assert_eq!(SoundName::from("HUD_Toast_Soundset").0, 0xA738_9CF6);
        assert_eq!(SoundName::from("horse_breaking_start").0, 0x6A31_0DBF);
        assert_eq!(RadioStation::named("OFF").0, 0x077E_9145);
    }
}
