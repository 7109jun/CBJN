//! Colab Server core: wire types, the (Linux-only) server and the client library.
//! Shared by the `cs` CLI and the `cs-desktop` GUI.

pub mod cli;
pub mod client;
pub mod common;
pub mod gist;
#[cfg(feature = "desktop")]
pub mod desktop;
#[cfg(unix)]
pub mod server;

/// reqwest is built without a bundled TLS provider; install `ring` once per process.
pub fn init_tls() {
    #[allow(deprecated)] // the ring provider keeps the Windows/musl builds free of C deps
    let _ = rustls::crypto::ring::default_provider().install_default();
}
