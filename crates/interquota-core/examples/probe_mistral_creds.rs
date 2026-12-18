//! Probe local Mistral Vibe discovery without decrypting credentials.
//!
//! Run with: `cargo run -p interquota-core --example probe_mistral_creds`

use interquota_core::Provider;
use interquota_core::adapters::{
    OsExternalSecrets, OsFiles, ReqwestHttp, SystemClock, system_locations,
};
use interquota_core::ports::ReaderContext;
use interquota_core::providers::local_reader;

fn main() {
    let Some(locations) = system_locations() else {
        eprintln!("locations unavailable");
        return;
    };
    let files = OsFiles;
    let external = OsExternalSecrets;
    let http = match ReqwestHttp::new() {
        Ok(http) => http,
        Err(error) => {
            eprintln!("http client unavailable: {}", error.message);
            return;
        }
    };
    let clock = SystemClock;
    let context = ReaderContext {
        files: &files,
        http: &http,
        clock: &clock,
        external: &external,
        locations: &locations,
    };

    let Some(reader) = local_reader(Provider::Mistral) else {
        eprintln!("Mistral local reader is unavailable");
        return;
    };
    let sessions = match reader.scan(&context) {
        Ok(sessions) => sessions,
        Err(error) => {
            eprintln!("scan failed: {:?} {}", error.status, error.message);
            return;
        }
    };
    println!("scan sessions={}", sessions.len());

    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("runtime unavailable: {error}");
            return;
        }
    };
    runtime.block_on(async {
        for (index, session) in sessions.into_iter().enumerate() {
            match session {
                Ok(session) => match session.usage.await {
                    Ok(usage) => println!(
                        "session[{index}] ok label={} plan={:?} windows={}",
                        session.label,
                        usage.plan,
                        usage.windows.len()
                    ),
                    Err(error) => println!(
                        "session[{index}] usage_err label={} status={:?} msg={}",
                        session.label, error.status, error.message
                    ),
                },
                Err(error) => println!(
                    "session[{index}] scan_err status={:?} msg={}",
                    error.status, error.message
                ),
            }
        }
    });
}
