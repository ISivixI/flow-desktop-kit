//! What the app and its root helper share. Neither trusts the other's idea of which systems
//! exist: both read the firmware through here.

pub mod efi;
pub mod sleep;
pub mod systems;

/// Where "Allow" puts the root helper. It must be a place only root can write to.
pub const HELPER: &str = "/usr/local/libexec/flow-switcher-helper";
