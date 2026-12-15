plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

val releaseSigningVariables = listOf(
    "ANDROID_KEYSTORE_PATH",
    "ANDROID_KEY_ALIAS",
    "ANDROID_KEY_PASSWORD",
    "ANDROID_STORE_PASSWORD"
)
val configuredReleaseSigningVariables =
    releaseSigningVariables.count { !System.getenv(it).isNullOrBlank() }
require(configuredReleaseSigningVariables == 0 || configuredReleaseSigningVariables == releaseSigningVariables.size) {
    "Android release signing requires ANDROID_KEYSTORE_PATH, ANDROID_KEY_ALIAS, ANDROID_KEY_PASSWORD, and ANDROID_STORE_PASSWORD."
}
val ciArm64Only = providers.gradleProperty("ciArm64Only").orNull == "true"
val appVersion = providers.gradleProperty("appVersion").orElse("0.0.0-dev").get().removePrefix("v")
val appVersionCode = providers.gradleProperty("appVersionCode").orElse("1").get().toInt()
val androidFfmpegAbis = if (ciArm64Only) {
    listOf("arm64-v8a")
} else {
    listOf("arm64-v8a", "x86_64")
}
val androidFfmpegFiles = androidFfmpegAbis.flatMap { abi ->
    listOf(
        file("src/main/jniLibs/$abi/libfetchx_ffmpeg.so"),
        file("src/main/jniLibs/$abi/libfetchx_ffprobe.so"),
    )
}
val verifyAndroidFfmpegLibraries = tasks.register("verifyAndroidFfmpegLibraries") {
    inputs.files(androidFfmpegFiles)
    doLast {
        val missing = androidFfmpegFiles.filterNot { it.isFile && it.length() > 0 }
        check(missing.isEmpty()) {
            "Cannot package Android media support; missing FFmpeg/FFprobe libraries: " +
                missing.joinToString { it.relativeTo(projectDir).path } +
                ". Build them with ANDROID_FFMPEG_ABIS=${androidFfmpegAbis.joinToString(",")} " +
                "bash ./scripts/build-android-ffmpeg.sh from the repository root."
        }
    }
}

tasks.matching { it.name.startsWith("merge") && it.name.endsWith("NativeLibs") }
    .configureEach {
        dependsOn(verifyAndroidFfmpegLibraries)
    }

android {
    namespace = "dev.fetchx.app"
    testBuildType = "phase30Test"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        applicationId = "dev.fetchx.app"
        minSdk = 26
        targetSdk = 35
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        versionCode = appVersionCode
        versionName = appVersion
        ndk {
            abiFilters.clear()
            if (ciArm64Only) {
                abiFilters.add("arm64-v8a")
            } else {
                abiFilters.addAll(listOf("arm64-v8a", "x86_64"))
            }
        }
    }

    signingConfigs {
        create("release") {
            if (configuredReleaseSigningVariables == releaseSigningVariables.size) {
                storeFile = file(System.getenv("ANDROID_KEYSTORE_PATH"))
                storePassword = System.getenv("ANDROID_STORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            signingConfig = signingConfigs.getByName("release")
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
        debug {
            applicationIdSuffix = ".debug"
            isDebuggable = true
        }
        create("phase30Test") {
            initWith(getByName("debug"))
            applicationIdSuffix = ".phase30test"
            matchingFallbacks += listOf("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlin {
        compilerOptions {
            jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
            excludes += listOf(
                "**/lib/armeabi-v7a/**",
                "**/lib/x86/**",
                "lib/armeabi-v7a/**",
                "lib/x86/**"
            )
            if (ciArm64Only) {
                excludes += listOf(
                    "**/lib/x86_64/**",
                    "lib/x86_64/**"
                )
            }
        }
    }
}

dependencies {
    implementation(project(":core"))
    implementation(project(":downloads"))
    implementation(project(":bridge"))
    implementation(project(":browser"))

    implementation(platform(libs.compose.bom))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.graphics)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons.extended)
    implementation(libs.kotlinx.coroutines.android)

    testImplementation(libs.junit)
    testImplementation(libs.kotlin.test)
    testImplementation(libs.kotlinx.coroutines.test)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.ext.junit)
}
