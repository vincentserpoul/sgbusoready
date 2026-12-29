plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// The workspace version in Cargo.toml is the single source of truth.
val appVersion: String = rootDir.resolve("../Cargo.toml").readLines()
    .firstNotNullOf { Regex("^version = \"(\\d+\\.\\d+\\.\\d+)\"$").find(it) }
    .groupValues[1]

// Set by the release workflow (or by hand); without it the release APK is unsigned.
val keystorePath: String? = System.getenv("SGBR_KEYSTORE")

android {
    namespace = "com.sgbuscommute"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.sgbuscommute"
        // Notification channels and foreground services need API 26.
        minSdk = 26
        targetSdk = 36
        // 1.2.3 -> 1002003
        versionCode = appVersion.split(".").fold(0) { code, part -> code * 1000 + part.toInt() }
        versionName = appVersion
        ndk { abiFilters += listOf("arm64-v8a") }
    }
    signingConfigs {
        if (keystorePath != null) {
            create("release") {
                storeFile = file(keystorePath)
                storePassword = System.getenv("SGBR_KEYSTORE_PASSWORD")
                keyAlias = "sgbr"
                keyPassword = System.getenv("SGBR_KEYSTORE_PASSWORD")
            }
        }
    }
    buildTypes {
        getByName("release") { signingConfig = signingConfigs.findByName("release") }
        getByName("debug") { isMinifyEnabled = false }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
    // The Rust cdylib is pre-built into src/main/jniLibs by cargo-ndk; AGP only
    // packages it, so no NDK / externalNativeBuild config is needed here.
}

dependencies {
    // Kotlin glue: NotificationCompat. 1.17.0+ adds the Android 16 Live Update
    // promotion APIs (setRequestPromotedOngoing / setShortCriticalText).
    implementation("androidx.core:core-ktx:1.20.0")
}
