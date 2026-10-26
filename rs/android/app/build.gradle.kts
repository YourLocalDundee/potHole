import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.pothole.app"
    compileSdk = 36

    defaultConfig {
        // Beside today's app (com.pothole.app) while the rewrite is tried out.
        applicationId = "com.pothole.app.next"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.5.0-m10b"
        // The three ABIs the plan ships ("Native library rules"); MapLibre would add 32-bit x86 too.
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    // One APK per ABI as well, the size Play gives each phone, for installing by hand.
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
            isUniversalApk = true
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            // Signed with the debug key until the Play release (milestone 13).
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

dependencies {
    // The map (PLAN-REWRITE.md: MapLibre Native). It brings a few small AndroidX pieces of its own; the app's code
    // uses framework Views only.
    implementation("org.maplibre.gl:android-sdk:13.6.1")
}
