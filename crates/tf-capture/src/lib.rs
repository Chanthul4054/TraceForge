//! Browser capture. Windows + Google Chrome only in the MVP.
pub mod browser;
pub mod cdp;
pub mod profile;
#[cfg(feature = "testkit")]
pub mod testkit;
