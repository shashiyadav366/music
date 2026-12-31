# Music — basic Android build

A minimal, standalone Android app (`com.music.app`, plain Java, no
third-party dependencies) so this repository produces an installable
APK. It is a basic shell only: the full player is the Rust desktop
workspace in the repository root (`crates/`), which does not target
Android yet.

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
