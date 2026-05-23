//! IEC 60870-5-101 / 104 library (Rust).
//!
//! Copyright © Core Embedded Labs. Proprietary — see repository `LICENSE`.
//!
//! This crate provides protocol building blocks and a **commercial license gate**
//! for limiting information objects and ASDU types until a valid license is installed.
//!
//! ## Licensing model
//!
//! - **Evaluation:** [`LicenseManager::runtime_limits`] returns [`limits::RuntimeLimits::evaluation`]
//!   when no license has been applied.
//! - **Commercial:** customers receive a signed token from you; call [`LicenseManager::apply_license`].
//!
//! Embed your Ed25519 **public** key at build time with `IEC60870_LICENSE_PUBLIC_HEX`
//! or at runtime via [`LicenseManager::with_public_key_hex`]. Keep the private key offline.

pub mod asdu;
mod asdu_transport;
pub mod cs101;
pub mod cs104;
mod error;
pub mod limits;
pub mod license;
pub mod registry;
mod shutdown;

pub use asdu_transport::AsduSender;
pub use error::{Error, LicenseError, ProtocolError};
pub use shutdown::install_ctrl_c_exit;
pub use license::{LicenseManager, LicensePayload, VerifiedLicense};
pub use limits::RuntimeLimits;

/// Library metadata for support and version pinning.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
