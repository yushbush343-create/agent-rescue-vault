//! Host-only TCP loopback relay transport fixture. No public listener, TLS,
//! deployment, provider adapter, credentials or automatic retry. A caller
//! explicitly services one accepted connection; each connection dispatches
//! at most one bounded request. HTTP framing does not authenticate a caller.
#![forbid(unsafe_code)]

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod transport;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub use transport::*;
