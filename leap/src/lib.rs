//! Native module artifact storage and opt-in in-process source elaboration.
pub mod artifact;

#[cfg(feature = "embedded")]
mod meta;

#[cfg(feature = "embedded")]
include!("engine.rs");

#[cfg(feature = "embedded")]
pub mod embedded;
