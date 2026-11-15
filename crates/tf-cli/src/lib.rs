//! TraceForge command-line library. The binary in `main.rs` is a thin wrapper.
pub mod generate;
pub mod record;
/// Session storage lives in `tf-store`; re-exported under the name the CLI has always used.
pub mod session {
    pub use tf_store::file::*;
    pub use tf_store::*;
}
