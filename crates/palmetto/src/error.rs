use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    NotInGame,
    EntityGone,
    UnknownModel,
    WrongModelKind,
    ModelStreaming,
    ModelNotLoaded,
    UnknownWeapon,
    NoInventory,
    NotFound,
    InvalidArgument(&'static str),
    Refused(&'static str),
    Unsupported(&'static str),
    Io(&'static str),
    NoSuchExport,
    Busy,
    Failed(&'static str),
    NotReady,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotInGame => f.write_str("not in game (no player yet)"),
            Error::EntityGone => f.write_str("the entity no longer exists"),
            Error::UnknownModel => f.write_str("the game has no such model"),
            Error::WrongModelKind => f.write_str("wrong kind of model"),
            Error::ModelStreaming => f.write_str("the model is still streaming in"),
            Error::ModelNotLoaded => f.write_str("the model did not stream in in time"),
            Error::UnknownWeapon => f.write_str("the game has no such weapon"),
            Error::NoInventory => f.write_str("the ped has no inventory"),
            Error::NotFound => f.write_str("nothing found"),
            Error::InvalidArgument(what) => write!(f, "invalid argument: {what}"),
            Error::Refused(what) => write!(f, "the game refused: {what}"),
            Error::Unsupported(what) => write!(f, "not supported in this build yet: {what}"),
            Error::Io(what) => write!(f, "file error: {what}"),
            Error::NoSuchExport => f.write_str("no such mod or export (or the mod isn't running)"),
            Error::Busy => f.write_str("the other mod is busy; try again"),
            Error::NotReady => f.write_str("not ready yet"),
            Error::Failed(what) => write!(f, "failed: {what}"),
        }
    }
}

pub type Result<T, E = Error> = core::result::Result<T, E>;
