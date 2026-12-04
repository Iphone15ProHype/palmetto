use palmetto_rt::link;
use palmetto_rt::ui;

use crate::{Error, Game, Result};

pub use palmetto_rt::ui::{Arg as MovieArg, GameMovie, Out as MovieValue};

pub struct Movie {
    inner: ui::Movie,
}

fn err(e: ui::CallError) -> Error {
    match e {
        ui::CallError::NotReady => Error::NotReady,
        ui::CallError::NotAs3 => Error::Unsupported("the movie isn't an ActionScript 3 movie"),
        ui::CallError::BadPath => Error::InvalidArgument("path with a NUL"),
        ui::CallError::Failed => Error::Failed("the movie has no such function or variable"),
    }
}

impl Game<'_> {
    pub fn load_movie(&self, bytes: &'static [u8]) -> Result<Movie> {
        if bytes.len() < 8 || !matches!(&bytes[..3], b"FWS" | b"GFX") {
            return Err(Error::InvalidArgument("not a SWF/GFX movie"));
        }
        let (slot, _) = link::slot();
        unsafe { ui::Movie::load_bytes(bytes, slot) }
            .map(|inner| Movie { inner })
            .map_err(Error::Refused)
    }

    pub fn request_movie(&self, name: &str) -> Result<Movie> {
        let (slot, _) = link::slot();
        unsafe { ui::Movie::request(name, slot) }
            .map(|inner| Movie { inner })
            .map_err(Error::Refused)
    }

    pub fn request_movie_hash(&self, hash: u32) -> Result<Movie> {
        let (slot, _) = link::slot();
        unsafe { ui::Movie::request_hash(hash, slot) }
            .map(|inner| Movie { inner })
            .map_err(Error::Refused)
    }
}

impl Game<'_> {
    pub fn game_movies(&self) -> alloc::vec::Vec<GameMovie> {
        ui::game_movies()
    }

    pub fn hide_game_movie(&self, movie: &GameMovie) {
        ui::hide_game_movie(movie);
    }

    pub fn show_game_movie(&self, movie: &GameMovie) -> Result<()> {
        if ui::show_game_movie(movie) {
            Ok(())
        } else {
            Err(Error::EntityGone)
        }
    }

    pub fn game_movie_get(&self, movie: &GameMovie, path: &str) -> Result<MovieValue> {
        ui::game_movie_get(movie, path).map_err(err)
    }

    pub fn game_movie_set(&self, movie: &GameMovie, path: &str, value: MovieArg<'_>) -> Result<()> {
        ui::game_movie_set(movie, path, value).map_err(err)
    }
}

impl Movie {
    pub fn ready(&self, _g: &Game<'_>) -> bool {
        self.inner.ready()
    }

    pub fn show(&mut self, _g: &Game<'_>) -> Result<()> {
        if !self.inner.ready() {
            return Err(Error::NotReady);
        }
        self.inner.show().map_err(Error::Refused)
    }

    pub fn hide(&mut self, _g: &Game<'_>) {
        self.inner.hide();
    }

    pub fn is_shown(&self) -> bool {
        self.inner.on_screen()
    }

    pub fn call(&self, _g: &Game<'_>, path: &str, args: &[MovieArg<'_>]) -> Result<MovieValue> {
        self.inner.call(path, args).map_err(err)
    }

    pub fn get(&self, _g: &Game<'_>, path: &str) -> Result<MovieValue> {
        self.inner.get(path).map_err(err)
    }

    pub fn set(&self, _g: &Game<'_>, path: &str, value: MovieArg<'_>) -> Result<()> {
        self.inner.set(path, value).map_err(err)
    }

    pub fn name_hash(&self) -> u32 {
        self.inner.name_hash()
    }

    pub fn release(self, g: &Game<'_>) {
        g.defer_release(self.inner.release());
    }
}
