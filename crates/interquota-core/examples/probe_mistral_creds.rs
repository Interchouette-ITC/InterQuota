use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use base64::Engine as _;
use interquota_core::Provider;
use interquota_core::adapters::{
    OsExternalSecrets, OsFiles, ReqwestHttp, SystemClock, system_locations,
};
use interquota_core::ports::{
    ExternalSecrets, FileAccess, HttpClient, HttpRequest, Method, ReaderContext,
};
use interquota_core::providers::local_reader;
use pbkdf2::pbkdf2_hmac;
use serde_json::Value;
use sha1::Sha1;
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

fn decrypt_desktop(
    files: &OsFiles,
    external: &OsExternalSecrets,
    config_dir: &std::path::Path,
) -> (Value, String) {
    let config: Value = serde_json::from_slice(
        &files
            .read(&config_dir.join("config.json"))
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    let encoded = config["authOidcTokens"]["value"].as_str().unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    let password = external
        .safe_storage_password("le-chat-desktop")
        .unwrap()
        .unwrap();
    let mut key = [0u8; 16];
    pbkdf2_hmac::<Sha1>(&password, b"saltysalt", 1, &mut key);
    let plain = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &[b' '; 16].into())
        .decrypt_padded_vec::<Pkcs7>(&bytes[3..])
        .unwrap();
    let desk: Value = serde_json::from_slice(&plain).unwrap();
    let org = config["lastOrganizationId"].as_str().unwrap().to_owned();
    (desk, org)
}

async fn check(
    http: &ReqwestHttp,
    name: &str,
    token: &str,
    organization: Option<&str>,
    workspace: Option<&str>,
) {
    let mut headers = vec![
        ("authorization", format!("Bearer {token}")),
        ("accept", "application/json".into()),
    ];
    if let Some(organization) = organization {
        headers.push(("x-external-organization-id", organization.to_owned()));
    }
    if let Some(workspace) = workspace {
        headers.push(("x-external-workspace-id", workspace.to_owned()));
    }
    let request = HttpRequest {
        method: Method::Get,
        url: "https://api.mistral.ai/v1/billing/subscription".into(),
        headers,
        json: None,
        form: None,
    };
    match http.send(request).await {
        Ok(response) => println!(
            "{name}: status={} body_keys={:?}",
            response.status,
            response
                .json
                .as_object()
                .map(|object| object.keys().cloned().collect::<Vec<_>>())
        ),
        Err(error) => println!("{name}: err {}", error.message),
    }
}

fn main() {
    let locations = system_locations().unwrap();
    let files = OsFiles;
    let external = OsExternalSecrets;
    let http = ReqwestHttp::new().unwrap();
    let clock = SystemClock;
    let context = ReaderContext {
        files: &files,
        http: &http,
        clock: &clock,
        external: &external,
        locations: &locations,
    };

    let cli = external
        .lookup("ai.mistral.vibe.oidc", "cli-oidc:v1:tokens")
        .unwrap()
        .unwrap();
    let cli: Value = serde_json::from_slice(&cli).unwrap();
    println!(
        "cli id_exp={} access_exp={} now={}",
        cli["id_token_expires_at"],
        cli["expires_at"],
        now()
    );
    let (desk, desk_org) =
        decrypt_desktop(&files, &external, &locations.config.join("le-chat-desktop"));
    let tokens = &desk["tokens"];
    println!(
        "desk idExp={} expAt={} now={}",
        tokens["idTokenExpiresAt"],
        tokens["expiresAt"],
        now()
    );

    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let org = cli["tenant"]["organization_id"].as_str().unwrap();
        let ws = cli["tenant"]["workspace_id"].as_str().unwrap();
        check(
            &http,
            "cli-id",
            cli["id_token"].as_str().unwrap(),
            Some(org),
            Some(ws),
        )
        .await;
        check(
            &http,
            "cli-access",
            cli["access_token"].as_str().unwrap(),
            Some(org),
            Some(ws),
        )
        .await;
        check(
            &http,
            "desk-id",
            tokens["idToken"].as_str().unwrap(),
            Some(&desk_org),
            None,
        )
        .await;
        check(
            &http,
            "desk-access",
            tokens["accessToken"].as_str().unwrap(),
            Some(&desk_org),
            None,
        )
        .await;

        let sessions = local_reader(Provider::Mistral)
            .unwrap()
            .scan(&context)
            .unwrap();
        println!("scan sessions={}", sessions.len());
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
