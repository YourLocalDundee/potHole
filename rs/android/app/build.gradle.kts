import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Push messages (Firebase Cloud Messaging, src/push): built in only when app/google-services.json is there, the file
// Firebase's console gives (kept out of git). Its values become the string resources Google's own Gradle plugin would
// write, so Firebase starts by itself; a package the file doesn't list gets none and no push.
val pushFile = file("google-services.json")
@Suppress("UNCHECKED_CAST")
fun pushStrings(pkg: String): Map<String, String> {
    if (!pushFile.exists()) return emptyMap()
    val json = groovy.json.JsonSlurper().parse(pushFile) as Map<String, Any?>
    val project = json["project_info"] as Map<String, Any?>
    val client = (json["client"] as List<Map<String, Any?>>).firstOrNull {
        ((it["client_info"] as Map<String, Any?>)["android_client_info"] as Map<String, Any?>)["package_name"] == pkg
    } ?: return emptyMap()
    val key = (client["api_key"] as List<Map<String, Any?>>).first()["current_key"] as String
    return mapOf(
        "google_app_id" to (client["client_info"] as Map<String, Any?>)["mobilesdk_app_id"] as String,
        "gcm_defaultSenderId" to project["project_number"] as String,
        "project_id" to project["project_id"] as String,
        "google_api_key" to key,
        "google_crash_reporting_api_key" to key,
    )
}

android {
    namespace = "com.pothole.app"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.pothole.app"
        minSdk = 26
        targetSdk = 36
        // Above today's app (0.4.10 is 25), so at the cutover Play's build updates it in place, signed with the same key.
        versionCode = 122
        versionName = "0.6.12"
        // The three ABIs the plan ships ("Native library rules"); MapLibre would add 32-bit x86 too.
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    // One APK per ABI as well, the size Play gives each phone, for installing by hand.
    splits {
        abi {
            // Not for a bundle: Play splits it by ABI itself, and the two can't be built together.
            isEnable = gradle.startParameter.taskNames.none { it.contains("bundle", ignoreCase = true) }
            reset()
            include("arm64-v8a", "armeabi-v7a", "x86_64")
            isUniversalApk = true
        }
    }

    // "next" installs beside today's app (com.pothole.app) for trying it out; "play" is the Play Store's, which takes
    // today's app's place (PLAN-REWRITE.md "Cutover at Play launch").
    flavorDimensions += "channel"
    productFlavors {
        create("next") {
            dimension = "channel"
            applicationIdSuffix = ".next"
            versionNameSuffix = "-next"
            manifestPlaceholders["appLabel"] = "potHole next"
            pushStrings("com.pothole.app.next").forEach { (name, value) -> resValue("string", name, value) }
        }
        create("play") {
            dimension = "channel"
            manifestPlaceholders["appLabel"] = "potHole"
            pushStrings("com.pothole.app").forEach { (name, value) -> resValue("string", name, value) }
        }
    }
    // The push code, or its do-nothing twin; the manifest's PushService is on only with the first.
    sourceSets["main"].java.srcDir(if (pushFile.exists()) "src/push/java" else "src/nopush/java")
    defaultConfig { manifestPlaceholders["pushOn"] = pushFile.exists().toString() }

    // The release key today's app is signed with (mobile/keystore.properties, kept out of git; a copy is on minime's
    // SECRETS drive). Without it, release builds fall back to the debug key.
    val keystore = rootProject.file("../../mobile/keystore.properties")
    val keys = Properties().apply { if (keystore.exists()) keystore.inputStream().use { load(it) } }
    signingConfigs {
        if (keystore.exists()) {
            create("release") {
                storeFile = rootProject.file("../../mobile/" + keys.getProperty("storeFile"))
                storePassword = keys.getProperty("storePassword")
                keyAlias = keys.getProperty("keyAlias")
                keyPassword = keys.getProperty("keyPassword")
            }
        }
    }

    // The engine libraries compressed in the APK (2026-11-17): the arm64 download 30 MB to about 13 MB (28.6 MB of
    // libraries deflate to 10.6), for the download page and the in-app updates. Android unpacks them on install,
    // so they take about 11 MB more on the phone.
    packaging { jniLibs { useLegacyPackaging = true } }

    buildFeatures { buildConfig = true }
    buildTypes {
        // BENCH: each search shows its times (Wire.kt, `Search.withTimes`). Off in every build people install.
        debug { buildConfigField("boolean", "BENCH", "false") }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            // Play shows crash stacks from native code with these.
            ndk { debugSymbolLevel = "SYMBOL_TABLE" }
            buildConfigField("boolean", "BENCH", "false")
        }
        // The release build with the times shown, for measuring on the emulator (`./gradlew assembleNextBench`). Never
        // uploaded: build.sh and the download page take `release`.
        create("bench") {
            initWith(getByName("release"))
            matchingFallbacks += "release"
            buildConfigField("boolean", "BENCH", "true")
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
    // The OpenGL ES build (HANDOFF.md, plan D3): runs on every device, 10.8 MB raw / 3.8 MB deflated on arm64 against the
    // default Vulkan build's 12.8 / 4.5. Never the multi-backend artifact, which ships both.
    implementation("org.maplibre.gl:android-sdk-opengl:13.6.1")
    // Routing on the phone with downloaded road tiles (PLAN-REWRITE.md "Routing and navigation"). 0.6.4 bundles
    // Valhalla 3.9.1, the version minime's tiles are built with. The app calls only its raw JSON methods.
    implementation("io.github.rallista:valhalla-mobile:0.6.4")
    // Its config types (ValhallaConfig), which its POM lists only for runtime.
    implementation("io.github.rallista:valhalla-models-config:0.6.0")
    // Installs src/main/baseline-prof.txt on a sideloaded APK (Play does it itself): plan D5. About 40 KB.
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    // Push messages, only in a build with app/google-services.json (see the top of this file).
    if (pushFile.exists()) implementation("com.google.firebase:firebase-messaging:26.0.2")
}
