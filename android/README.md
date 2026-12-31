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
- **Phase 3:** catalogue/library (`am-applemusic` API calls and HLS
  manifests) behind the bridge.
- **Phase 4:** playback — FairPlay decryption and decoding from the
  desktop crates, output through Android `AudioTrack` instead of the
  desktop-only WASAPI/ALSA/CoreAudio and `rust-glass` UI.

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
