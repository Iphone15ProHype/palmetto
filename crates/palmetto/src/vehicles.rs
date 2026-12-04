use palmetto_rt::command::{self as raw, Args, Handle};
use palmetto_rt::layout::game as cmd;

use crate::{Error, Ped, Result, Vehicle};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Seat {
    Driver,
    Passenger(u8),
}

impl Seat {
    pub fn script_index(self) -> i32 {
        match self {
            Seat::Driver => -1,
            Seat::Passenger(n) => n as i32,
        }
    }

    pub fn from_script_index(i: i32) -> Option<Seat> {
        match i {
            -1 => Some(Seat::Driver),
            0..=14 => Some(Seat::Passenger(i as u8)),
            _ => None,
        }
    }

    fn engine_index(self) -> u32 {
        (self.script_index() + 1) as u32
    }
}

impl<'g> Vehicle<'g> {
    fn handle_checked(&self) -> Result<Handle> {
        self.handle()
    }

    pub fn passenger_seats(&self) -> Result<u32> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?);
        let n = unsafe { raw::call(&cmd::GET_VEHICLE_MAX_PASSENGERS, &a, 1) }.i32();
        Ok(n.max(0) as u32)
    }

    pub fn occupant(&self, seat: Seat) -> Result<Option<Ped<'g>>> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?).i32(seat.script_index());
        let h = unsafe { raw::call(&cmd::VEHICLE_SEAT_OCCUPANT, &a, 2) }.handle();
        Ok(Ped::from_ptr(unsafe { raw::entity_from_handle(h) }))
    }

    pub fn driver(&self) -> Result<Option<Ped<'g>>> {
        self.occupant(Seat::Driver)
    }

    pub fn occupants(&self) -> Result<alloc::vec::Vec<(Seat, Ped<'g>)>> {
        let mut out = alloc::vec::Vec::new();
        let seats = self.passenger_seats()?;
        for s in core::iter::once(Seat::Driver).chain((0..seats.min(15) as u8).map(Seat::Passenger)) {
            if let Some(p) = self.occupant(s)? {
                out.push((s, p));
            }
        }
        Ok(out)
    }

    pub fn is_seat_free(&self, seat: Seat) -> Result<bool> {
        self.seat_free_raw(seat.script_index())
    }

    pub fn has_free_seat(&self) -> Result<bool> {
        self.seat_free_raw(-2)
    }

    fn seat_free_raw(&self, seat: i32) -> Result<bool> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?).i32(seat);
        Ok(unsafe { raw::call(&cmd::IS_VEHICLE_SEAT_FREE, &a, 1) }.bool())
    }

    pub fn set_engine_on(&self, on: bool, instantly: bool, stay_off: bool) -> Result<()> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?).bool(on).bool(instantly).bool(stay_off);
        unsafe { raw::call(&cmd::SET_VEHICLE_ENGINE_ON, &a, 0) };
        Ok(())
    }

    pub fn is_engine_on(&self) -> Result<bool> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?);
        Ok(unsafe { raw::call(&cmd::IS_VEHICLE_ENGINE_ON, &a, 1) }.bool())
    }
}

impl Vehicle<'_> {
    pub fn set_power_percent(&self, percent: f32) -> Result<()> {
        if !percent.is_finite() || !(-99.0..=100.0).contains(&percent) {
            return Err(Error::InvalidArgument("the power change is -99 to 100 percent"));
        }
        let mut a = Args::new();
        a.handle(self.handle_checked()?).f32(percent);
        unsafe { raw::call(&cmd::MODIFY_VEHICLE_TOP_SPEED, &a, 0) };
        Ok(())
    }

    pub fn power_percent(&self) -> Result<f32> {
        unsafe { palmetto_rt::engine::vehicle_top_speed_pct(self.live()?) }.ok_or(Error::Refused("the vehicle has no damage state"))
    }

    pub fn set_dirt(&self, dirt: f32) -> Result<()> {
        if !dirt.is_finite() || !(0.0..=1.0).contains(&dirt) {
            return Err(Error::InvalidArgument("dirt is 0 to 1"));
        }
        let mut a = Args::new();
        a.handle(self.handle_checked()?).f32(dirt);
        unsafe { raw::call(&cmd::SET_VEHICLE_DIRT_LEVEL, &a, 0) };
        Ok(())
    }

    pub fn dirt(&self) -> Result<f32> {
        unsafe { palmetto_rt::engine::vehicle_dirt(self.live()?) }.ok_or(Error::Refused("the vehicle has no paint state"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Door {
    FrontLeft,
    FrontRight,
    RearLeft,
    RearRight,
    Hood,
    Trunk,
}

impl Door {
    pub fn index(self) -> i32 {
        self as i32
    }
}

impl Vehicle<'_> {
    pub fn door_count(&self) -> Result<u32> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?);
        Ok(unsafe { raw::call(&cmd::GET_VEHICLE_DOOR_COUNT, &a, 1) }.i32().max(0) as u32)
    }

    pub fn wheel_count(&self) -> Result<u32> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?);
        Ok(unsafe { raw::call(&cmd::GET_VEHICLE_WHEEL_COUNT, &a, 1) }.i32().max(0) as u32)
    }

    pub fn door_open_ratio(&self, door: Door) -> Result<f32> {
        let mut a = Args::new();
        a.handle(self.handle_checked()?).i32(door.index());
        Ok(unsafe { raw::call(&cmd::GET_VEHICLE_DOOR_ANGLE_RATIO, &a, 1) }.f32())
    }
}

impl Ped<'_> {
    pub fn put_in_vehicle(&self, vehicle: &Vehicle<'_>, seat: Seat) -> Result<()> {
        let (ped, veh) = (self.live()?, vehicle.live()?);
        if seat != Seat::Driver && seat.script_index() as u32 >= vehicle.passenger_seats()? {
            return Err(Error::InvalidArgument("the vehicle has no such seat"));
        }
        if unsafe { palmetto_rt::engine::seat_ped(ped, veh, seat.engine_index()) } {
            Ok(())
        } else {
            Err(Error::Refused("the ped can't be seated"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Seat;

    #[test]
    fn seat_numbers() {
        assert_eq!(Seat::Driver.script_index(), -1);
        assert_eq!(Seat::Driver.engine_index(), 0);
        assert_eq!(Seat::Passenger(0).engine_index(), 1);
        assert_eq!(Seat::from_script_index(-1), Some(Seat::Driver));
        assert_eq!(Seat::from_script_index(2), Some(Seat::Passenger(2)));
        assert_eq!(Seat::from_script_index(-2), None);
        assert_eq!(Seat::from_script_index(15), None);
    }
}
