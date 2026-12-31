//! The desktop Rust core on Android, behind JNI.
//!
//! Phase 1: `am-auth` linked and callable. Phase 2: the full desktop
//! sign-in flow (ADI provisioning, SRP, 2FA, media token) with the
//! session persisted in the desktop's own `session.json` format.
//! Phase 3: catalogue search through `am-applemusic`.
//! Phase 4: playback — `AppleTrackSource` (manifest, FairPlay
//! decryption, decode) streaming PCM into Android `AudioTrack` through
//! Java callbacks on the hosting activity.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jstring, JNI_TRUE};
use jni::{JNIEnv, JavaVM};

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

fn pending_sign_in() -> &'static Mutex<Option<(am_auth::SignIn, am_auth::PendingTwoFactor, String, String)>>
{
    static PENDING: OnceLock<
        Mutex<Option<(am_auth::SignIn, am_auth::PendingTwoFactor, String, String)>>,
    > = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(None))
}

static VM: OnceLock<JavaVM> = OnceLock::new();
static PLAYER: OnceLock<GlobalRef> = OnceLock::new();
static PLAY_GEN: AtomicU64 = AtomicU64::new(0);
static PAUSED: AtomicBool = AtomicBool::new(false);

#[no_mangle]
pub extern "system" fn JNI_OnLoad(vm: JavaVM, _reserved: *mut std::ffi::c_void) -> jint {
    let _ = VM.set(vm);
    jni::sys::JNI_VERSION_1_6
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

fn signed_result(signed: &am_auth::SignedIn, fallback_name: &str) -> String {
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

/// Persist the session exactly like the desktop app, so catalogue,
/// FairPlay keys and (later) renewal all read the same file.
fn save_session(data_dir: &str, signed: &am_auth::SignedIn, developer_token: &str) {
    let dir = PathBuf::from(data_dir);
    let store = am_applemusic::SessionStore::new(dir.join("session.json"));
    let mut session = am_applemusic::Session::new(
        signed.media_user_token.clone(),
        developer_token.to_string(),
    );
    session.storefront = signed
        .storefront
        .as_deref()
        .and_then(|v| am_auth::catalog_storefront(Some(v)))
        .or_else(|| signed.storefront.clone());
    session.store = signed.store.clone();
    session.store_windows = signed.store_windows.clone();
    let _ = store.save(&session);
}

fn load_session(data_dir: &str) -> Option<am_applemusic::Session> {
    let dir = PathBuf::from(data_dir);
    am_applemusic::SessionStore::new(dir.join("session.json")).load()
}

async fn build_client(
    session: &am_applemusic::Session,
) -> Result<am_applemusic::AppleClient, String> {
    let storefront = session
        .storefront
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "us".to_string());
    let config = am_applemusic::ClientConfig {
        storefront: am_core::Storefront(storefront),
        ..Default::default()
    };
    let client =
        am_applemusic::AppleClient::new(config).map_err(|e| e.to_string())?;
    client.set_credentials(session.credentials());
    client
        .ensure_token(Duration::from_secs(600))
        .await
        .map_err(|e| e.to_string())?;
    Ok(client)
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
        Ok(s) => s.with_device(device).with_assertion(assertion.clone()),
        Err(error) => return format!("ERR:{error}"),
    };
    if let Ok(text) = tokio::fs::read_to_string(dir.join("store_device.json")).await {
        if let Ok(store) = am_auth::adi::State::from_json(&text) {
            sign_in = sign_in.with_store_device(store);
        }
    }
    match sign_in.begin().await {
        Ok(am_auth::Outcome::Done(signed)) => {
            save_session(&data_dir, &signed, &assertion);
            signed_result(&signed, &email)
        }
        Ok(am_auth::Outcome::TwoFactor(pending)) => {
            let message = match &pending.sms {
                Some(phone) => format!("Code sent by SMS to {}", phone.number),
                None => "Verification code sent to your trusted devices".to_string(),
            };
            *pending_sign_in().lock().unwrap() =
                Some((sign_in, pending, data_dir, email));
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
    let Some((sign_in, pending, data_dir, email)) = taken else {
        return "ERR:No sign-in in progress. Start again.".to_string();
    };
    match sign_in.verify(pending.clone(), &code).await {
        Ok(signed) => {
            let developer_token = fetch_developer_token().await;
            save_session(&data_dir, &signed, &developer_token);
            signed_result(&signed, &email)
        }
        Err(error) => {
            // Keep the pending step so a mistyped code can be retried.
            *pending_sign_in().lock().unwrap() =
                Some((sign_in, pending, data_dir, email));
            format!("ERR:{error}")
        }
    }
}

fn clean_field(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\t' || c == '\n' || c == '|' { ' ' } else { c })
        .collect()
}

/// Client with only the public developer token (scraped from the web
/// bundle): enough for catalogue search and song previews, no sign-in.
async fn build_client_anon(storefront: &str) -> Result<am_applemusic::AppleClient, String> {
    let config = am_applemusic::ClientConfig {
        storefront: am_core::Storefront(storefront.to_string()),
        ..Default::default()
    };
    let client = am_applemusic::AppleClient::new(config).map_err(|e| e.to_string())?;
    client.sign_in().await.map_err(|e| e.to_string())?;
    Ok(client)
}

async fn run_search(query: String, data_dir: String) -> String {
    // Search needs only the public developer token, so it works with no
    // sign-in; a saved session is used when there is one.
    let client = match load_session(&data_dir) {
        Some(session) => build_client(&session).await,
        None => build_client_anon("us").await,
    };
    let client = match client {
        Ok(c) => c,
        Err(e) => return format!("ERR:Catalogue: {e}"),
    };
    match client.search(&query, "songs", 20).await {
        Ok(body) => {
            let mut out = String::new();
            if let Some(songs) = body.songs {
                for song in songs.data {
                    out.push_str(&format!(
                        "{}\t{}\t{}\t{}\n",
                        song.id,
                        clean_field(&song.attributes.name),
                        clean_field(&song.attributes.artist_name),
                        clean_field(&song.attributes.album_name),
                    ));
                }
            }
            let trimmed = out.trim_end().to_string();
            if trimmed.is_empty() {
                "ERR:No songs found".to_string()
            } else {
                trimmed
            }
        }
        Err(e) => format!("ERR:Search failed: {e}"),
    }
}

// --- Playback plumbing -------------------------------------------------------

fn player_configure(env: &mut JNIEnv, rate: i32, channels: i32, encoding: i32) -> bool {
    let Some(player) = PLAYER.get() else {
        return false;
    };
    env.call_method(
        player.as_obj(),
        "configureAudio",
        "(III)V",
        &[
            JValue::Int(rate),
            JValue::Int(channels),
            JValue::Int(encoding),
        ],
    )
    .is_ok()
}

fn player_write(env: &mut JNIEnv, bytes: &[u8]) -> bool {
    let Some(player) = PLAYER.get() else {
        return false;
    };
    let arr = match env.new_byte_array(bytes.len() as i32) {
        Ok(a) => a,
        Err(_) => return false,
    };
    let signed: Vec<i8> = bytes.iter().map(|b| *b as i8).collect();
    if env.set_byte_array_region(&arr, 0, &signed).is_err() {
        return false;
    }
    match env.call_method(
        player.as_obj(),
        "writeAudio",
        "([BII)I",
        &[
            JValue::Object(&arr),
            JValue::Int(0),
            JValue::Int(bytes.len() as i32),
        ],
    ) {
        Ok(v) => v.i().unwrap_or(0) > 0,
        Err(_) => false,
    }
}

fn player_status(env: &mut JNIEnv, message: &str) {
    let Some(player) = PLAYER.get() else {
        return;
    };
    let Ok(text) = env.new_string(message) else {
        return;
    };
    let _ = env.call_method(
        player.as_obj(),
        "onNativeStatus",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&text)],
    );
}

fn current(gen: u64) -> bool {
    PLAY_GEN.load(Ordering::Relaxed) == gen
}

fn playback_thread(gen: u64, song_id: String, data_dir: String) {
    use am_audio::TrackSource;

    let dir = PathBuf::from(&data_dir);
    let opened = runtime().block_on(async move {
        let Some(session) = load_session(&data_dir) else {
            return Err("No saved session. Sign in first.".to_string());
        };
        let client = build_client(&session).await?;
        let store = am_applemusic::SessionStore::new(dir.join("session.json"));
        let keys: std::sync::Arc<dyn am_applemusic::KeySource> = std::sync::Arc::new(
            am_applemusic::FpsKeySource::new(reqwest::Client::new(), store, dir.join("fps.der")),
        );
        am_applemusic::AppleTrackSource::open(
            &client,
            &song_id,
            keys,
            None,
            am_core::AudioFormat::Normal,
            None,
            None,
        )
        .await
        .map_err(|e| format!("Open failed: {e}"))
    });

    let source = match opened {
        Ok(s) => s,
        Err(e) => {
            report_status(gen, &e);
            return;
        }
    };
    pump_pcm(Box::new(source), gen);
}

fn report_status(gen: u64, message: &str) {
    if let Some(vm) = VM.get() {
        if let Ok(mut env) = vm.attach_current_thread() {
            if current(gen) {
                player_status(&mut env, message);
            }
        }
    }
}

/// Shared decode-and-play loop for full streams and previews alike:
/// configures the AudioTrack from the source quality, then pumps PCM.
fn pump_pcm(mut source: Box<dyn am_audio::TrackSource>, gen: u64) {
    use am_audio::TrackSource;

    let quality = source.quality();
    // Encoding codes shared with the Java side: 0 = PCM float, 1 = PCM 16-bit.
    let (encoding, sample_bytes) = match quality.sample_kind {
        am_core::SampleKind::F32 => (0i32, 4usize),
        am_core::SampleKind::S16 => (1i32, 2usize),
        other => {
            if let Some(vm) = VM.get() {
                if let Ok(mut env) = vm.attach_current_thread() {
                    if current(gen) {
                        player_status(
                            &mut env,
                            &format!(
                                "Unsupported sample format {:?} at {} Hz (codec {:?})",
                                other, quality.sample_rate, quality.codec
                            ),
                        );
                    }
                }
            }
            return;
        }
    };
    let src_channels = usize::from(quality.channels.count()).max(1);
    let use_channels = src_channels.min(2);
    let src_frame = src_channels * sample_bytes;

    let Some(vm) = VM.get() else { return };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    if !current(gen) {
        return;
    }
    if !player_configure(
        &mut env,
        quality.sample_rate as i32,
        use_channels as i32,
        encoding,
    ) {
        player_status(&mut env, "Audio output setup failed");
        return;
    }
    player_status(&mut env, "Playing");

    let mut buf = vec![0u8; 32 * 1024];
    loop {
        if !current(gen) {
            player_status(&mut env, "Stopped");
            return;
        }
        if PAUSED.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        let n = match source.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                if current(gen) {
                    player_status(&mut env, &format!("Playback error: {e}"));
                }
                return;
            }
        };
        if n == 0 {
            if current(gen) {
                player_status(&mut env, "Finished");
            }
            return;
        }
        let chunk: Vec<u8> = if use_channels == src_channels {
            buf[..n].to_vec()
        } else {
            // Keep the first two channels of each frame.
            let frames = n / src_frame;
            let mut out = Vec::with_capacity(frames * use_channels * sample_bytes);
            for f in 0..frames {
                let start = f * src_frame;
                out.extend_from_slice(&buf[start..start + use_channels * sample_bytes]);
            }
            out
        };
        if chunk.is_empty() {
            continue;
        }
        if !player_write(&mut env, &chunk) {
            if current(gen) {
                player_status(&mut env, "Audio write failed");
            }
            return;
        }
    }
}

/// No-sign-in playback: fetch the song's public preview clip (developer
/// token only, no FairPlay), decode it from a temp file and pump it
/// through the same AudioTrack loop as a full stream.
fn preview_thread(gen: u64, song_id: String, data_dir: String) {
    use am_audio::TrackSource;

    let dir = PathBuf::from(&data_dir);
    let opened: Result<Box<dyn TrackSource>, String> = runtime().block_on(async move {
        let client = match load_session(&data_dir) {
            Some(session) => build_client(&session).await?,
            None => build_client_anon("us").await?,
        };
        let storefront = client.config().storefront.0.clone();
        let body: serde_json::Value = client
            .request(
                reqwest::Method::GET,
                &format!("/v1/catalog/{storefront}/songs/{song_id}"),
                &[("l", "en-US".to_string())],
                false,
                None,
            )
            .await
            .map_err(|e| format!("Song lookup failed: {e}"))?;
        let url = body
            .pointer("/data/0/attributes/previews/0/url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "No preview available for this song".to_string())?
            .to_string();
        let bytes = reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Preview download failed: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("Preview download failed: {e}"))?;
        let path = dir.join("preview.m4a");
        tokio::fs::write(&path, &bytes)
            .await
            .map_err(|e| format!("Preview cache failed: {e}"))?;
        let src = am_audio::source::FileTrackSource::open(&path)
            .map_err(|e| format!("Preview decode failed: {e}"))?;
        Ok(Box::new(src) as Box<dyn TrackSource>)
    });
    match opened {
        Ok(source) => pump_pcm(source, gen),
        Err(e) => report_status(gen, &e),
    }
}

// --- JNI exports -------------------------------------------------------------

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

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeSearch(
    mut env: JNIEnv,
    _class: JClass,
    query: JString,
    data_dir: JString,
) -> jstring {
    let query = from_jstring(&mut env, &query);
    let data_dir = from_jstring(&mut env, &data_dir);
    let result = runtime().block_on(run_search(query, data_dir));
    to_jstring(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeSetPlayer(
    env: JNIEnv,
    _class: JClass,
    player: JObject,
) {
    if PLAYER.get().is_none() {
        if let Ok(global) = env.new_global_ref(player) {
            let _ = PLAYER.set(global);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativePlay(
    mut env: JNIEnv,
    _class: JClass,
    song_id: JString,
    data_dir: JString,
) {
    let song_id = from_jstring(&mut env, &song_id);
    let data_dir = from_jstring(&mut env, &data_dir);
    let gen = PLAY_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    PAUSED.store(false, Ordering::Relaxed);
    std::thread::spawn(move || playback_thread(gen, song_id, data_dir));
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativePlayPreview(
    mut env: JNIEnv,
    _class: JClass,
    song_id: JString,
    data_dir: JString,
) {
    let song_id = from_jstring(&mut env, &song_id);
    let data_dir = from_jstring(&mut env, &data_dir);
    let gen = PLAY_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    PAUSED.store(false, Ordering::Relaxed);
    std::thread::spawn(move || preview_thread(gen, song_id, data_dir));
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeSetPaused(
    _env: JNIEnv,
    _class: JClass,
    paused: jboolean,
) {
    PAUSED.store(paused == JNI_TRUE, Ordering::Relaxed);
}

#[no_mangle]
pub extern "system" fn Java_com_music_app_MainActivity_nativeStop(
    _env: JNIEnv,
    _class: JClass,
) {
    PLAY_GEN.fetch_add(1, Ordering::Relaxed);
    PAUSED.store(false, Ordering::Relaxed);
}
