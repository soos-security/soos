// soos Android app: a Trusted Web Activity shell around the soos-remote web app plus the
// heartbeat (GitHub #735, ADR 2026-12-11). The release build is unsigned, not debuggable, not
// minified and byte-reproducible; the owner signs it outside the repository
// (Docs/RELEASING.md section 2.7). Build through scripts/android_build.sh.
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
}

// The version is [workspace.package] version of Cargo.toml, passed by scripts/android_build.sh
// (versionCode = major * 10000 + minor * 100 + patch; spec section 3.6).
val soosVersionName: String = providers.gradleProperty("soos.versionName").orNull
    ?: error("soos.versionName is not set: build through scripts/android_build.sh")
val soosVersionCode: Int = providers.gradleProperty("soos.versionCode").orNull?.toIntOrNull()
    ?: error("soos.versionCode is not set: build through scripts/android_build.sh")

android {
    namespace = "org.soos.remote"
    compileSdk = 36
    buildToolsVersion = "35.0.0"

    defaultConfig {
        applicationId = "org.soos.remote"
        minSdk = 29
        targetSdk = 36
        versionCode = soosVersionCode
        versionName = soosVersionName
    }

    buildTypes {
        release {
            isDebuggable = false
            isMinifyEnabled = false
            // Reproducible bytes: no version-control information inside the APK.
            vcsInfo.include = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        buildConfig = false
    }

    // No Google-encrypted dependency report inside the APK.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }

    lint {
        abortOnError = true
        warningsAsErrors = false
        checkReleaseBuilds = false
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

// Reproducible bytes: no baseline (ART) profile is merged into the APK.
tasks.configureEach {
    if (name.contains("ArtProfile")) {
        enabled = false
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidbrowserhelper)
    implementation(libs.zxing.core)

    testImplementation(libs.junit)
}
