//! Browser capture. Windows + Google Chrome only in the MVP.
pub mod browser;
pub mod capture;
pub mod cdp;
pub mod network;
pub mod profile;
#[cfg(feature = "testkit")]
pub mod testkit;
