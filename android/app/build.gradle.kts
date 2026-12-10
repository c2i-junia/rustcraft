// The app: a GameActivity (`MainActivity`) that loads the game's library and its asset pack,
// both built by `tools/dev/android.sh` into `rust/` beside this file.
plugins {
    id("com.android.application")
}

// The version the game shows, and the code Android compares to update the app: given by
// `tools/dev/android.sh` (the CI's release builds), else those of a development build.
val versionNameOf = providers.gradleProperty("rustcraft.versionName").getOrElse("dev")
val versionCodeOf = providers.gradleProperty("rustcraft.versionCode").getOrElse("1").toInt()

// A release key from the environment (the CI's secret), else the debug key of the machine.
val releaseKeystore = System.getenv("RUSTCRAFT_ANDROID_KEYSTORE")

android {
    namespace = "dev.rustcraft.game"
    compileSdk = 36
    buildToolsVersion = "37.0.0"

    defaultConfig {
        applicationId = "dev.rustcraft.game"
        // Android 10: Vulkan 1.1 is required from it on every new 64-bit device
        minSdk = 29
        targetSdk = 36
        versionCode = versionCodeOf
        versionName = versionNameOf
    }

    signingConfigs {
        if (releaseKeystore != null) {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("RUSTCRAFT_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("RUSTCRAFT_ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("RUSTCRAFT_ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        getByName("release") {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    sourceSets {
        getByName("main") {
            jniLibs.directories.add("rust/jniLibs")
            assets.directories.add("rust/assets")
        }
    }

    packaging {
        // compressed in the APK, a third of its size, and written out at the install
        jniLibs.useLegacyPackaging = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // the version whose C sources android-activity 0.6 builds into the game's library
    implementation("androidx.games:games-activity:2.0.2")
    implementation("androidx.appcompat:appcompat:1.7.1")
    // one Kotlin library: appcompat's and an older one's split jdk7 and jdk8 parts clash
    implementation(platform("org.jetbrains.kotlin:kotlin-bom:1.8.22"))
}
