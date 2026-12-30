//! Small blocking HTTP helper shared by the AI client and the importers.
//!
//! Uses `reqwest` with rustls and the ring crypto provider so no OpenSSL is
//! required at build time.

use std::sync::Once;
use std::time::Duration;

static TLS_INIT: Once = Once::new();

/// Install the rustls ring provider once per process.
#[allow(deprecated)]
pub fn init_tls() {
    TLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Build a blocking HTTP client with the given request timeout.
pub fn blocking_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    init_tls();
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(15))
        .user_agent(format!("minispot/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| format!("не удалось создать HTTP-клиент: {err}"))
}
