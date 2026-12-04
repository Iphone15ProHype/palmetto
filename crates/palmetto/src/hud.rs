use alloc::string::String;
use alloc::vec::Vec;

use palmetto_rt::engine::gameui as ui;
use palmetto_rt::math::Vec3;

use palmetto_rt::engine::Pool;

use crate::game::Follow;
use crate::{Error, Game, Ped, Result, Vehicle};

const HELP_FOREVER_MS: u32 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlipType(pub u32);

impl BlipType {
    pub const WAYPOINT: BlipType = BlipType::named("BLIP_STYLE_WAYPOINT");
    pub const LOCATION: BlipType = BlipType::named("BLIP_STYLE_LOCATION");
    pub const OBJECTIVE: BlipType = BlipType::named("BLIP_STYLE_OBJECTIVE");
    pub const CAR: BlipType = BlipType::named("BLIP_STYLE_CAR");
    pub const RADIUS: BlipType = BlipType::named("BLIP_STYLE_RADIUS");
    pub const RADIUS_OUTLINE: BlipType = BlipType::named("BLIP_STYLE_RADIUS_OUTLINE");

    pub const FRIENDLY: BlipType = BlipType::named("BLIP_STYLE_FRIENDLY");
    pub const ENEMY: BlipType = BlipType::named("BLIP_STYLE_ENEMY");
    pub const NEUTRAL: BlipType = BlipType::named("BLIP_STYLE_NEUTRAL");
    pub const FLASH: BlipType = BlipType::named("BLIP_STYLE_WARNING_FLASH");
    pub const RADIUS_FLASH: BlipType = BlipType::named("BLIP_STYLE_RADIUS_FLASH");
    pub const RED: BlipType = BlipType::named("BLIP_STYLE_DEBUG_RED");
    pub const GREEN: BlipType = BlipType::named("BLIP_STYLE_DEBUG_GREEN");
    pub const BLUE: BlipType = BlipType::named("BLIP_STYLE_DEBUG_BLUE");
    pub const YELLOW: BlipType = BlipType::named("BLIP_STYLE_DEBUG_YELLOW");
    pub const PINK: BlipType = BlipType::named("BLIP_STYLE_DEBUG_PINK");

    pub const fn named(name: &str) -> Self {
        BlipType(palmetto_rt::hash::joaat(name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Blip(u32);

impl Blip {
    pub fn id(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subtitle(u32);

impl Subtitle {
    pub fn id(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlipInfo {
    pub kind: BlipType,
    pub position: Option<Vec3>,
    pub applied: bool,
    pub removing: bool,
}

impl Game<'_> {
    pub fn text(&self, label: u32) -> Option<String> {
        palmetto_rt::engine::text(label)
    }

    pub fn replace_text(&self, label: u32, text: &str) -> Result<()> {
        let room = self.text_room(label);
        match ui::replace_text(label, text, room) {
            Ok(room) => {
                self.set_text_room(label, room);
                Ok(())
            }
            Err(None) => Err(Error::NotFound),
            Err(Some(_)) => Err(Error::InvalidArgument("text longer than the label's current text")),
        }
    }

    pub fn help_text(&self, text: &str, ms: u32) -> Result<()> {
        if ui::show_text_for(text, ms) {
            Ok(())
        } else {
            Err(Error::NotInGame)
        }
    }

    pub fn help_text_until_cleared(&self, text: &str) -> Result<()> {
        self.help_text(text, HELP_FOREVER_MS)
    }

    pub fn clear_help_text(&self) -> Result<()> {
        if ui::clear_text() {
            Ok(())
        } else {
            Err(Error::NotInGame)
        }
    }

    pub fn big_message(&self, title: &str, subtitle: &str, seconds: f32) -> Result<()> {
        if !(seconds.is_finite() && seconds > 0.0) {
            return Err(Error::InvalidArgument("seconds must be positive"));
        }
        if ui::show_titled(title, subtitle, seconds) {
            Ok(())
        } else {
            Err(Error::NotInGame)
        }
    }

    pub fn subtitle(&self, text: &str, ms: u32) -> Result<Subtitle> {
        if text.is_empty() {
            return Err(Error::InvalidArgument("empty subtitle"));
        }
        ui::show_subtitle(text, ms).map(Subtitle).ok_or(Error::NotInGame)
    }

    pub fn remove_subtitle(&self, line: Subtitle) {
        ui::remove_subtitle(line.0);
    }

    pub fn blip_types(&self) -> Vec<BlipType> {
        ui::blip_types().into_iter().map(BlipType).collect()
    }

    pub fn waypoint_blip_type(&self) -> Result<BlipType> {
        ui::waypoint_blip_type().filter(|&h| h != 0).map(BlipType).ok_or(Error::NotInGame)
    }

    pub fn add_blip(&self, kind: BlipType, at: Vec3) -> Result<Blip> {
        if !(at.x.is_finite() && at.y.is_finite() && at.z.is_finite()) {
            return Err(Error::InvalidArgument("non-finite position"));
        }
        if ui::blip_mgr() == 0 {
            return Err(Error::NotInGame);
        }
        ui::create_point_blip(kind.0, at)
            .map(Blip)
            .ok_or(Error::Refused("blip (unknown type, or no free blip)"))
    }

    pub fn blip_exists(&self, blip: Blip) -> bool {
        ui::blip_from_id(blip.0) != 0
    }

    pub fn blip_info(&self, blip: Blip) -> Result<BlipInfo> {
        let f = ui::blip_fields(blip.0).ok_or(Error::EntityGone)?;
        Ok(BlipInfo {
            kind: BlipType(f.type_hash),
            position: f.point.map(|p| Vec3::new(p[0], p[1], p[2])),
            applied: f.applied == 1,
            removing: f.removing != 0,
        })
    }

    pub fn remove_blip(&self, blip: Blip) -> Result<()> {
        self.unfollow(blip.0);
        if ui::remove_blip(blip.0) {
            Ok(())
        } else {
            Err(Error::EntityGone)
        }
    }

    pub fn add_radius_blip(&self, kind: BlipType, at: Vec3, radius: f32) -> Result<Blip> {
        if !(at.x.is_finite() && at.y.is_finite() && at.z.is_finite()) {
            return Err(Error::InvalidArgument("non-finite position"));
        }
        if !(radius.is_finite() && radius > 0.0) {
            return Err(Error::InvalidArgument("radius must be positive"));
        }
        if ui::blip_mgr() == 0 {
            return Err(Error::NotInGame);
        }
        ui::create_radius_blip(kind.0, at, radius)
            .map(Blip)
            .ok_or(Error::Refused("blip (unknown type, or no free blip)"))
    }

    pub fn add_blip_on_vehicle(&self, kind: BlipType, vehicle: &Vehicle<'_>) -> Result<Blip> {
        let at = vehicle.position()?;
        let blip = self.add_blip(kind, at)?;
        self.follow(Follow {
            blip: blip.0,
            ent: vehicle.live()?,
            slot: vehicle.slot,
            pool: Pool::Vehicles,
        });
        Ok(blip)
    }

    pub fn add_blip_on_ped(&self, kind: BlipType, ped: &Ped<'_>) -> Result<Blip> {
        let at = ped.position()?;
        let blip = self.add_blip(kind, at)?;
        self.follow(Follow {
            blip: blip.0,
            ent: ped.live()?,
            slot: ped.slot,
            pool: Pool::Peds,
        });
        Ok(blip)
    }

    pub fn set_blip_name(&self, blip: Blip, name: &str) -> Result<()> {
        ui::set_blip_name(blip.0, name).then_some(()).ok_or(Error::EntityGone)
    }

    pub fn set_blip_label(&self, blip: Blip, label: u32) -> Result<()> {
        ui::set_blip_label(blip.0, label).then_some(()).ok_or(Error::EntityGone)
    }

    pub fn set_blip_type(&self, blip: Blip, kind: BlipType) -> Result<()> {
        if !self.blip_exists(blip) {
            return Err(Error::EntityGone);
        }
        ui::set_blip_type(blip.0, kind.0)
            .then_some(())
            .ok_or(Error::Refused("no such blip type"))
    }

    pub fn set_blip_style(&self, blip: Blip, style: BlipType, on: bool) -> Result<()> {
        ui::set_blip_style(blip.0, style.0, on).then_some(()).ok_or(Error::EntityGone)
    }

    pub fn blip_styles(&self, blip: Blip) -> Vec<BlipType> {
        ui::blip_styles(blip.0).into_iter().map(BlipType).collect()
    }

    pub fn set_waypoint(&self, at: Vec3) -> Result<()> {
        if !(at.x.is_finite() && at.y.is_finite() && at.z.is_finite()) {
            return Err(Error::InvalidArgument("non-finite position"));
        }
        ui::set_waypoint(at.x, at.y, at.z).then_some(()).ok_or(Error::NotInGame)
    }

    pub fn clear_waypoint(&self) -> Result<()> {
        ui::clear_waypoint().then_some(()).ok_or(Error::NotInGame)
    }

    pub fn blip_count(&self) -> Option<(u32, u32)> {
        ui::blip_pool_usage()
    }
}

#[cfg(test)]
mod tests {
    use super::BlipType;

    #[test]
    fn waypoint_type_hash() {
        assert_eq!(BlipType::WAYPOINT.0, 0x85C4_987B);
        assert_eq!(BlipType::RED.0, 0x66C7_28B8);
        assert_eq!(BlipType::FLASH.0, 0x9C49_F9FA);
    }
}
