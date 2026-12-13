//! Shared plumbing for every larp crate and tool.
//!
//! * [`config`]: where the user's files live (never inside the repository).
//! * [`policy`]: the runtime half of rule #1, refusing to write
//!   game-derived data into the source tree.
//! * [`logging`]: one tracing setup for all binaries.
//! * [`poison`]: the driver-compile poison store, the shaders whose host
//!   compile crashed the host driver's compiler.

pub mod config;
pub mod cpusets;
pub mod logging;
pub mod pad;
pub mod poison;
pub mod policy;
pub mod switch;

pub use config::Config;
pub use policy::{PolicyError, ensure_outside_repo};
