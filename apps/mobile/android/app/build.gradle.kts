plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "dev.karyalabs.matty"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.karyalabs.matty"
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    // The key Google Play knows us by (docs/mobile-release.md). Without it a
    // release is signed for development, which runs on a phone and Play refuses.
    val uploadKey = providers.environmentVariable("MATTY_UPLOAD_KEYSTORE").orNull
    if (uploadKey != null) {
        signingConfigs.create("upload") {
            storeFile = file(uploadKey)
            keyAlias = "upload"
            storePassword = providers.environmentVariable("MATTY_UPLOAD_PASSWORD").get()
            keyPassword = storePassword
        }
    }

    buildTypes {
        release {
            signingConfig = signingConfigs.getByName(if (uploadKey != null) "upload" else "debug")
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

// Both halves of the certificate check have to be of one version.
val verifier =
    providers.fileContents(layout.projectDirectory.file("../../../../Cargo.lock")).asText.map {
        val name = "rustls-platform-verifier-android"
        Regex("name = \"$name\"\nversion = \"(.+)\"").find(it)?.groupValues?.get(1)
            ?: error("$name is not in Cargo.lock")
    }

dependencies {
    implementation("org.rustls:rustls-platform-verifier:${verifier.get()}")
}
