//! The desktop Rust core on Android, behind JNI.
//!
//! Phase 1: `am-auth` linked and callable. Phase 2 (this file): the full
//! desktop sign-in flow — ADI device provisioning, SRP password step,
//! two-factor verification, media-user-token exchange — driven from
//! Android screens. Later phases add catalogue and playback the same way.
//!
//! Result protocol returned to Java (pipe-separated):
//!   `OK|<display name>|<storefront>|<media user token>`
//!   `2FA|<message>`
//!   `ERR|<message>`

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;

const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

fn pending_sign_in() -> &'static Mutex<Option<(am_auth::SignIn, am_auth::PendingTwoFactor)>> {
    static PENDING: OnceLock<Mutex<Option<(am_auth::SignIn, am_auth::PendingTwoFactor)>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(None))
}

fn to_jstring(env: &mut JNIEnv, text: String) -> jstring {
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn from_jstring(env: &mut JNIEnv, value: &JString) -> String {
    env.get_string(value)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn signed_result(signed: am_auth::SignedIn, fallback_name: &str) -> String {
    let name = signed
        .display_name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| fallback_name.to_string());
    let storefront = signed.storefront.clone().unwrap_or_default();
    format!(
        "OK|{}|{}|{}",
        name.replace('|', "/"),
        storefront.replace('|', "/"),
        signed.media_user_token.replace('|', "/")
    )
}

/// The developer token the media-token exchange needs as its assertion.
/// Same public flow the desktop uses (`am-applemusic::Client::sign_in`):
/// scrape the JWT out of the music.apple.com web bundle. Empty on failure,
/// which the exchange treats as "try anyway".
async fn fetch_developer_token() -> String {
    let client = reqwest::Client::new();
    let html = match client
        .get("https://music.apple.com")
        .header("User-Agent", BROWSER_AGENT)
        .send()
        .await
    {
        Ok(r) => match r.text().await {
            Ok(t) => t,
            Err(_) => return String::new(),
        },
        Err(_) => return String::new(),
    };
    let Some(start) = html.find("/assets/index~") else {
        return String::new();
    };
    let rest = &html[start..];
    let Some(end) = rest.find(".js") else {
        return String::new();
    };
    let url = format!("https://music.apple.com{}", &rest[..end + 3]);
    let js = match client
        .get(&url)
        .header("User-Agent", BROWSER_AGENT)
        .send()
        .await
    {
        Ok(r) => match r.text().await {
            Ok(t) => t,
            Err(_) => return String::new(),
        },
        Err(_) => return String::new(),
    };
    let Some(jwt_start) = js.find("eyJ") else {
        return String::new();
    };
    let token: String = js[jwt_start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
        .collect();
    if token.matches('.').count() == 2 && token.len() > 20 {
        token
    } else {
        String::new()
    }
}

async fn run_sign_in(email: String, password: String, data_dir: String) -> String {
    let dir = PathBuf::from(&data_dir);
    if let Err(error) = am_auth::provision::ensure_device_state(&dir).await {
        return format!("ERR:Device setup failed: {error}");
    }
    let device_text = match tokio::fs::read_to_string(dir.join("auth_device.json")).await {
        Ok(t) => t,
        Err(error) => return format!("ERR:Device state missing: {error}"),
    };
    let device = match am_auth::adi::State::from_json(&device_text) {
        Ok(d) => d,
        Err(error) => return format!("ERR:Invalid device state: {error}"),
    };
    let assertion = fetch_developer_token().await;
    let mut sign_in = match am_auth::SignIn::new(email.clone(), password) {
        Ok(s) => s.with_device(device).with_assertion(assertion),
        Err(error) => return format!("ERR:{error}"),
    };
    if let Ok(text) = tokio::fs::read_to_string(dir.join("store_device.json")).await {
        if let Ok(store) = am_auth::adi::State::from_json(&text) {
            sign_in = sign_in.with_store_device(store);
        }
    }
    match sign_in.begin().await {
        Ok(am_auth::Outcome::Done(signed)) => signed_result(signed, &email),
        Ok(am_auth::Outcome::TwoFactor(pending)) => {
            let message = match &pending.sms {
                Some(phone) => format!("Code sent by SMS to {}", phone.number),
                None => "Verification code sent to your trusted devices".to_string(),
            };
            *pending_sign_in().lock().unwrap() = Some((sign_in, pending));
            format!("2FA|{message}")
        }
        Ok(am_auth::Outcome::NeedsSetup(step)) => {
            format!("ERR:Apple setup step needed: {step}")
        }
        Err(error) => format!("ERR:{error}"),
    }
}

async fn run_verify(code: String) -> String {
    let taken = pending_sign_in().lock().unwrap().take();
    let Some((sign_in, pending)) = taken else {
        return "ERR:No sign-in in progress. Start again.".to_string();
    };
    match sign_in.verify(pending.clone(), &code).await {
        Ok(signed) => signed_result(signed, ""),
        Err(error) => {
            // Keep the pending step so a mistyped code can be retried.
            *pending_sign_in().lock().unwrap() = Some((sign_in, pending));
            format!("ERR:{error}")
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let storefront =
        am_auth::catalog_storefront(Some("143441")).unwrap_or_else(|| "unknown".to_string());
    let text = format!(
        "Rust core am-android {} alive | am-auth linked, storefront 143441 -> {}",
        env!("CARGO_PKG_VERSION"),
        storefront
    );
    to_jstring(&mut env, text)
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeSignIn(
    mut env: JNIEnv,
    _class: JClass,
    email: JString,
    password: JString,
    data_dir: JString,
) -> jstring {
    let email = from_jstring(&mut env, &email);
    let password = from_jstring(&mut env, &password);
    let data_dir = from_jstring(&mut env, &data_dir);
    let result = runtime().block_on(run_sign_in(email, password, data_dir));
    to_jstring(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeVerify(
    mut env: JNIEnv,
    _class: JClass,
    code: JString,
) -> jstring {
    let code = from_jstring(&mut env, &code);
    let result = runtime().block_on(run_verify(code));
    to_jstring(&mut env, result)
}
