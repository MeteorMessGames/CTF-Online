//! File-format support for Capture the Flag (commercial v3.x).
//!
//! No original game data is embedded. The map codec needs a 40-byte pair
//! table that must be read from the user's own copy of the game
//! (see [`mapcodec::Table::from_unpacked_exe`]).

pub mod bin;
pub mod lzexe;
pub mod pcx;
pub mod mapcodec;
pub mod save;
pub mod woods;
pub mod mapedit;
