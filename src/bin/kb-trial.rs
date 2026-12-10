//! Trial binary for spec 0004 (T1): does a kb binary run here, and can it reach GitHub with the
//! operating system verifying certificates?
use std::process::ExitCode;

use ureq::tls::{RootCerts, TlsConfig};

const URL: &str = "https://api.github.com";

fn main() -> ExitCode {
    println!(
        "kb trial binary ({} {})",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .user_agent("pkb-cli")
        .build()
        .into();
    match agent.get(URL).call() {
        Ok(response) => {
            println!("ok: reached {URL} ({})", response.status());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: couldn't reach {URL}: {error}");
            ExitCode::FAILURE
        }
    }
}
