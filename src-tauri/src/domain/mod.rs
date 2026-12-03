//! Dependency-free core logic. Kept free of Tauri and third-party crates so
//! it can be unit-tested with plain `rustc --test` (see domain/tests.rs).

pub mod archive_rules;
pub mod compat;
pub mod engine_rules;
pub mod game_log;
pub mod openmw_cfg;
pub mod platform;
pub mod umo_progress;
pub mod version;

#[cfg(test)]
mod tests;
