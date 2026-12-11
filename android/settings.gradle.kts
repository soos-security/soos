// soos Android app: a Trusted Web Activity shell plus the heartbeat (GitHub #735, ADR
// 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install"). Not part of
// the Cargo workspace.
// Every dependency is pinned in gradle/libs.versions.toml and verified against
// gradle/verification-metadata.xml; build through scripts/android_build.sh.

pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
    }
}

rootProject.name = "soos-android"
include(":app")
