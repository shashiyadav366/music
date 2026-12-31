plugins {
    id("com.android.application")
}

android {
    namespace = "com.music.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.music.app"
        minSdk = 24
        targetSdk = 35
        versionCode = 1
        versionName = "1.0"
    }

    buildTypes {
        release {
            // No signing config on purpose: the CI workflow builds the debug
            // variant only, which Android signs automatically with a local
            // debug key. No keystore and no secrets are needed.
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
