# Music — Android port

The desktop player (`crates/`, ~124k lines of Rust) is being ported to
Android phase by phase, reusing its core crates instead of rewriting
them:

- **Phase 1 (done):** the Rust core runs on the phone. `android/rust`
  (`am-android`) links `am-auth` — the same crate the desktop uses for
  Apple ID sign-in — into `libam_android.so`, built for
  `aarch64-linux-android` with `cargo-ndk` in CI and packaged into the
  APK's `jniLibs`. The app calls it through JNI and shows the result.
- **Phase 2 (done):** sign-in behind the bridge. The Android screens
  collect the Apple ID password and the 2FA code; `am-auth` does the
  SRP/CEK flow, ADI device provisioning (device state lives in the
  app's private files dir) and the media-token exchange. The resulting
  media user token and display name are kept in the app's private
  `SharedPreferences` for the next phases.
- **Phase 3 (done):** catalogue search behind the bridge
  (`am-applemusic` client with the persisted session). Sign-in now
  also writes the desktop-format `session.json`, which catalogue and
  FairPlay key requests read.
- **Phase 4 (done, MVP):** playback. `AppleTrackSource` (HLS manifest,
  FairPlay decryption, Symphonia decode) streams PCM from a Rust
  thread into the activity's `AudioTrack`. Quality is the desktop's
  "Normal" AAC tier for now; pause/resume/stop work, seek, queue,
  equalizer/effects and lock-screen controls come later. The track's
  sample format is reported in the status line if a stream ever uses
  one the Android output cannot take yet.

What will *not* carry over: bit-perfect exclusive output (an Android
audio concept that does not exist the same way) and the desktop window
effects/tray. Everything else — login, library, catalogue, lyrics,
equalizer/effects in `am-audio` — is platform-independent Rust and is
reused as-is.

## Build the APK (no keys needed)

The GitHub Actions workflow in `.github/workflows/android.yml` builds
`assembleDebug` and uploads `music-debug.apk` as a workflow artifact.
Debug builds are signed automatically with a local debug key, so
there is **no keystore and no secrets** to configure.

Locally, with JDK 17 and an Android SDK:

```bash
cd android
./gradlew assembleDebug
# APK: app/build/outputs/apk/debug/app-debug.apk
```
