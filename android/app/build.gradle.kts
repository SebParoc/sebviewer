import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val keystorePath: String? = System.getenv("S_VIEWER_KEYSTORE")
val hasReleaseKeystore = keystorePath != null && File(keystorePath).exists()

android {
    namespace = "com.sebparoc.sviewer"
    compileSdk = 35

    defaultConfig {
        // from before it was called S-viewer: with another id an update would be a second app, without the saved PCs
        applicationId = "com.sebparoc.sebviewer"
        minSdk = 26
        targetSdk = 35
        versionCode = (project.findProperty("viewerVersionCode") as String).toInt()
        versionName = project.findProperty("viewerVersionName") as String
    }

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                storeFile = File(keystorePath!!)
                storePassword = System.getenv("S_VIEWER_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("S_VIEWER_KEY_ALIAS") ?: "sebviewer"
                keyPassword = System.getenv("S_VIEWER_KEY_PASSWORD")
                    ?: System.getenv("S_VIEWER_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = if (hasReleaseKeystore) signingConfigs.getByName("release")
                            else signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    buildFeatures {
        compose = true
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    // foundation without Material: the look is s-style's (tools/style, ui/Tokens.kt)
    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")

    testImplementation("junit:junit:4.13.2")
    // the unit tests run without Android, whose own org.json only throws there
    testImplementation("org.json:json:20240303")
}
