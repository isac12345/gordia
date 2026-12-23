plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val keystore: String? = System.getenv("GORDIA_KEYSTORE")

android {
    namespace = "id.gordia.app"
    compileSdk = 34
    defaultConfig {
        applicationId = "id.gordia.app"
        minSdk = 30
        targetSdk = 34
        versionCode = (System.getenv("GITHUB_RUN_NUMBER") ?: "1").toInt()
        versionName = "0.2.0"
    }
    signingConfigs {
        if (keystore != null) create("tetap") {
            storeFile = file(keystore)
            storePassword = System.getenv("GORDIA_STORE_PASSWORD")
            keyAlias = System.getenv("GORDIA_KEY_ALIAS")
            keyPassword = System.getenv("GORDIA_STORE_PASSWORD")
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName(if (keystore != null) "tetap" else "debug")
        }
    }
    packaging { jniLibs { useLegacyPackaging = true } }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}
