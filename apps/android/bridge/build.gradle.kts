import org.gradle.api.tasks.OutputDirectory
import org.gradle.api.DefaultTask
import org.gradle.api.file.DirectoryProperty
import org.gradle.api.provider.ListProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.TaskAction
import org.gradle.process.ExecOperations
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.library)
}

abstract class GenerateUniFfiKotlinBindings : org.gradle.api.tasks.Exec() {
    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty
}

abstract class BuildNativeAndroidBridge @Inject constructor(
    private val execOperations: ExecOperations,
) : DefaultTask() {
    @get:Input
    abstract val androidAbis: ListProperty<String>

    @get:Input
    abstract val ndkDirectory: Property<String>

    @get:Input
    abstract val ndkHostPlatformTag: Property<String>

    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @TaskAction
    fun buildNativeLibraries() {
        val repositoryRoot = project.rootProject.projectDir.resolve("../..").canonicalFile
        val outputRoot = outputDirectory.get().asFile
        outputRoot.deleteRecursively()
        outputRoot.mkdirs()

        val ndkRoot = File(ndkDirectory.get())
        val hostTag = ndkHostPlatformTag.get()
        val ndkBin = ndkRoot.resolve("toolchains/llvm/prebuilt/$hostTag/bin")
        val sysroot = ndkRoot.resolve("toolchains/llvm/prebuilt/$hostTag/sysroot")
        val executableSuffix = if (hostTag.startsWith("windows")) ".exe" else ""
        val clang = ndkBin.resolve("clang$executableSuffix")
        val clangxx = ndkBin.resolve("clang++$executableSuffix")
        val llvmAr = ndkBin.resolve("llvm-ar$executableSuffix")
        val androidApi = 26

        for (abi in androidAbis.get()) {
            val rustTarget = when (abi) {
                "arm64-v8a" -> "aarch64-linux-android"
                "x86_64" -> "x86_64-linux-android"
                else -> error("Unsupported Android ABI for the Rust bridge: $abi")
            }
            val normalizedSysroot = sysroot.absolutePath.replace('\\', '/')
            val targetFlags = "--target=$rustTarget$androidApi --sysroot=$normalizedSysroot"
            val targetInclude = "$normalizedSysroot/usr/include/$rustTarget"
            val toolchainFile = ndkRoot.resolve("build/cmake/android.toolchain.cmake")
            val environment = mutableMapOf(
                "ANDROID_ABI" to abi,
                "ANDROID_NDK_HOME" to ndkRoot.absolutePath,
                "ANDROID_NDK_ROOT" to ndkRoot.absolutePath,
                "ANDROID_PLATFORM" to androidApi.toString(),
                "AR_$rustTarget" to llvmAr.absolutePath,
                "BINDGEN_EXTRA_CLANG_ARGS_${rustTarget.replace('-', '_')}" to
                    "$targetFlags -I$targetInclude",
                "CFLAGS_$rustTarget" to targetFlags,
                "CC_$rustTarget" to clang.absolutePath,
                "CLANG_PATH" to clang.absolutePath,
                "CMAKE_TOOLCHAIN_FILE_${rustTarget.replace('-', '_')}" to
                    toolchainFile.absolutePath,
                "CXX_$rustTarget" to clangxx.absolutePath,
                "CXXFLAGS_$rustTarget" to targetFlags,
                "CARGO_TARGET_${rustTarget.replace('-', '_').uppercase()}_LINKER" to
                    ndkBin.resolve("$rustTarget$androidApi-clang${if (hostTag.startsWith("windows")) ".cmd" else ""}").absolutePath,
            )

            if (hostTag.startsWith("windows")) {
                val nmake = findNmakeExecutable()
                    ?: error("NMake was not found. Install the Visual Studio C++ build tools to compile the Android bridge.")
                environment["CMAKE_GENERATOR_${rustTarget.replace('-', '_')}"] = "NMake Makefiles"
                environment["PATH"] = "${nmake.parent};${System.getenv("PATH").orEmpty()}"
            }

            execOperations.exec {
                workingDir(repositoryRoot)
                commandLine(
                    "cargo",
                    "build",
                    "--locked",
                    "--release",
                    "--target",
                    rustTarget,
                    "-p",
                    "fetchx-android-bridge",
                )
                environment(environment)
            }

            val library = repositoryRoot.resolve("target/$rustTarget/release/libfetchx_android_bridge.so")
            check(library.isFile) {
                "Rust Android bridge build succeeded but did not produce ${library.absolutePath}."
            }
            val abiOutputDirectory = outputRoot.resolve(abi)
            abiOutputDirectory.mkdirs()
            Files.copy(
                library.toPath(),
                abiOutputDirectory.resolve("libfetchx_android_bridge.so").toPath(),
                StandardCopyOption.REPLACE_EXISTING,
            )
        }
    }

    private fun findNmakeExecutable(): File? {
        val toolchainDirectory = System.getenv("VCToolsInstallDir")
            ?.let(::File)
            ?.resolve("bin/Hostx64/x64")
        if (toolchainDirectory?.resolve("nmake.exe")?.isFile == true) {
            return toolchainDirectory.resolve("nmake.exe")
        }

        val programFiles = System.getenv("ProgramFiles(x86)") ?: "C:/Program Files (x86)"
        val vswhere = File(programFiles, "Microsoft Visual Studio/Installer/vswhere.exe")
        if (!vswhere.isFile) {
            return null
        }

        val process = ProcessBuilder(
            vswhere.absolutePath,
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ).start()
        val installationPath = process.inputStream.bufferedReader().use { it.readText().trim() }
        if (process.waitFor() != 0 || installationPath.isEmpty()) {
            return null
        }

        val msvcDirectory = File(installationPath, "VC/Tools/MSVC")
        return msvcDirectory.listFiles()
            ?.sortedByDescending { it.name }
            ?.asSequence()
            ?.map { it.resolve("bin/Hostx64/x64/nmake.exe") }
            ?.firstOrNull { it.isFile }
    }
}

val repositoryRoot = rootProject.projectDir.resolve("../..").canonicalFile
val bindingOutputDirectory = layout.buildDirectory.dir("generated/uniffi/kotlin")
val phase30TestJniLibsDirectory = providers.gradleProperty("phase30TestJniLibs")
    .orNull
    ?.let { file(it) }
    ?.also { directory ->
        require(directory.isDirectory) {
            "phase30TestJniLibs must point to a built test-only JNI library directory."
        }
    }

val generateUniFfiKotlinBindings = tasks.register<GenerateUniFfiKotlinBindings>("generateUniFfiKotlinBindings") {
    val udlFile = repositoryRoot.resolve("crates/android-bridge/uniffi/android_bridge.udl")
    val configFile = repositoryRoot.resolve("crates/android-bridge/uniffi.toml")
    val bridgeManifest = repositoryRoot.resolve("crates/android-bridge/Cargo.toml")

    inputs.files(
        udlFile,
        configFile,
        bridgeManifest,
        repositoryRoot.resolve("Cargo.toml"),
        repositoryRoot.resolve("Cargo.lock"),
    )
    outputDirectory.set(bindingOutputDirectory)
    workingDir(repositoryRoot)
    commandLine(
        "cargo",
        "run",
        "--locked",
        "-p",
        "fetchx-android-bridge",
        "--features",
        "uniffi-cli",
        "--bin",
        "uniffi-bindgen",
        "--",
        "generate",
        udlFile.relativeTo(repositoryRoot).path,
        "--language",
        "kotlin",
        "--no-format",
        "--config",
        configFile.relativeTo(repositoryRoot).path,
        "--out-dir",
        outputDirectory.get().asFile.absolutePath,
    )
}

val ciArm64Only = providers.gradleProperty("ciArm64Only").orNull == "true"
val rustAndroidAbis = if (ciArm64Only) {
    listOf("arm64-v8a")
} else {
    listOf("arm64-v8a", "x86_64")
}
val rustJniLibsDirectory = layout.buildDirectory.dir("generated/rustJniLibs")
val ndkHostTag = when {
    System.getProperty("os.name").startsWith("Windows", ignoreCase = true) -> "windows-x86_64"
    System.getProperty("os.name").startsWith("Mac", ignoreCase = true) ->
        if (System.getProperty("os.arch").equals("aarch64", ignoreCase = true)) {
            "darwin-arm64"
        } else {
            "darwin-x86_64"
        }
    else -> "linux-x86_64"
}
val ndkRoot = sequenceOf(
    System.getenv("ANDROID_NDK_HOME"),
    System.getenv("ANDROID_NDK_ROOT"),
    System.getenv("ANDROID_SDK_ROOT")?.let { "$it/ndk/27.2.12479018" },
    System.getenv("ANDROID_HOME")?.let { "$it/ndk/27.2.12479018" },
).filterNotNull().firstOrNull { it.isNotBlank() }
    ?.let(::File)
    ?: error("Set ANDROID_NDK_HOME or ANDROID_SDK_ROOT to build the Rust Android bridge.")
require(ndkRoot.isDirectory) {
    "Android NDK directory does not exist: ${ndkRoot.absolutePath}"
}
val ndkBinDirectory = ndkRoot.resolve("toolchains/llvm/prebuilt/$ndkHostTag/bin")
val ndkExecutableSuffix = if (ndkHostTag.startsWith("windows")) ".exe" else ""

val buildNativeBridge = tasks.register<BuildNativeAndroidBridge>("buildNativeBridge") {
    inputs.files(fileTree(repositoryRoot) {
        include("Cargo.toml", "Cargo.lock", "crates/**")
        exclude("**/target/**", "**/build/**")
    })
    inputs.files(
        repositoryRoot.resolve(".cargo/config.toml"),
        ndkRoot.resolve("source.properties"),
        ndkBinDirectory.resolve("clang$ndkExecutableSuffix"),
        ndkBinDirectory.resolve("clang++$ndkExecutableSuffix"),
        ndkBinDirectory.resolve("llvm-ar$ndkExecutableSuffix"),
        ndkRoot.resolve("build/cmake/android.toolchain.cmake"),
    )
    outputDirectory.set(rustJniLibsDirectory)
    androidAbis.set(rustAndroidAbis)
    ndkDirectory.set(ndkRoot.absolutePath)
    ndkHostPlatformTag.set(ndkHostTag)
}

android {
    namespace = "dev.fetchx.bridge"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        minSdk = 26
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += if (ciArm64Only) {
                listOf("arm64-v8a")
            } else {
                listOf("arm64-v8a", "x86_64")
            }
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

    sourceSets {
        getByName("main") {
            jniLibs.directories += "src/main/jniLibs"
        }
        getByName("debug") {
            phase30TestJniLibsDirectory?.let { jniLibs.directories.add(it.absolutePath) }
        }
        getByName("androidTest") {
            assets.directories.add(repositoryRoot.resolve("migrations").absolutePath)
        }
    }
}

tasks.named("preBuild").configure {
    dependsOn(buildNativeBridge)
}

androidComponents {
    onVariants { variant ->
        variant.sources.jniLibs?.addGeneratedSourceDirectory(
            buildNativeBridge,
            BuildNativeAndroidBridge::outputDirectory,
        )
    }

    onVariants { variant ->
        variant.sources.kotlin?.addGeneratedSourceDirectory(
            generateUniFfiKotlinBindings,
            GenerateUniFfiKotlinBindings::outputDirectory,
        )
    }
}

dependencies {
    // :bridge implements the DownloadRepository interface from :core
    implementation(project(":core"))
    implementation(libs.kotlinx.coroutines.android)
    // UniFFI 0.29 uses JNA for FFI dispatch on Android.
    // The @aar classifier is required — it bundles libjnidispatch.so for each ABI.
    // Without it the plain JVM jar is used which lacks the native dispatch library,
    // causing UnsatisfiedLinkError at runtime on device.
    implementation("net.java.dev.jna:jna:5.17.0@aar")

    testImplementation(libs.junit)
    testImplementation(libs.kotlin.test)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.ext.junit)
}
