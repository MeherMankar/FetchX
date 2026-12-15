package dev.fetchx.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import dev.fetchx.bridge.uniffi.CoreConfig
import dev.fetchx.bridge.uniffi.DownloadPriorityDto
import dev.fetchx.bridge.uniffi.DownloadService
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.TimeUnit

@RunWith(AndroidJUnit4::class)
class MediaRuntimeInstrumentedTest {

    @Test
    fun packagedFfmpegAndFfprobeExecuteOnDevice() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val libraryDirectory = File(context.applicationInfo.nativeLibraryDir)

        listOf(
            "libfetchx_ffmpeg.so" to "ffmpeg version",
            "libfetchx_ffprobe.so" to "ffprobe version",
        ).forEach { (filename, versionPrefix) ->
            val executable = File(libraryDirectory, filename)
            assertTrue("$filename was not packaged", executable.isFile)
            assertTrue("$filename is not executable", executable.canExecute())
            val output = runTool(libraryDirectory, filename, "-version")
            assertTrue(
                "$filename returned unexpected version output:\n$output",
                output.lineSequence().firstOrNull()?.startsWith(versionPrefix) == true,
            )
        }

        val fixture = File(context.cacheDir, "ffmpeg-smoke-${System.nanoTime()}.wav")
        try {
            runTool(
                libraryDirectory,
                "libfetchx_ffmpeg.so",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=1000:duration=0.25",
                "-c:a",
                "pcm_s16le",
                fixture.absolutePath,
            )
            val probe = runTool(
                libraryDirectory,
                "libfetchx_ffprobe.so",
                "-v",
                "error",
                "-show_entries",
                "format=format_name",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
                fixture.absolutePath,
            )
            assertTrue("ffprobe did not recognize the generated WAV: $probe", "wav" in probe)
        } finally {
            fixture.delete()
        }
    }

    @Test
    fun androidBridgeQueuesVideoWithNativeYtDlp() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val root = File(context.filesDir, "native-ytdlp-smoke-${System.nanoTime()}").apply {
            check(mkdirs())
        }
        val downloads = File(root, "downloads").apply { check(mkdirs()) }
        val runtime = File(root, "runtime").apply { check(mkdirs()) }
        val nativeLibraryDirectory = context.applicationInfo.nativeLibraryDir
        val config = CoreConfig(
            databasePath = File(root, "fetchx.db").absolutePath,
            downloadsDir = downloads.absolutePath,
            runtimeDir = runtime.absolutePath,
            ytDlpExecutablePath = null,
            ffmpegExecutablePath = File(nativeLibraryDirectory, "libfetchx_ffmpeg.so").absolutePath,
            ffprobeExecutablePath = File(nativeLibraryDirectory, "libfetchx_ffprobe.so").absolutePath,
            ffmpegLibraryDirectory = nativeLibraryDirectory,
        )

        System.loadLibrary("jnidispatch")
        System.loadLibrary("fetchx_android_bridge")
        val service = DownloadService(config, null)
        try {
            service.pauseQueueDispatch()
            val id = service.addMediaDownload(
                "https://example.com/video",
                "video.mp4",
                File(downloads, "video.mp4").absolutePath,
                DownloadPriorityDto.NORMAL,
                null,
                null,
            )
            assertEquals("yt_dlp", service.getDownload(id)?.engine)
        } finally {
            service.shutdown()
            root.deleteRecursively()
        }
    }

    private fun runTool(libraryDirectory: File, filename: String, vararg arguments: String): String {
        val executable = File(libraryDirectory, filename)
        val processBuilder = ProcessBuilder(listOf(executable.absolutePath) + arguments)
            .redirectErrorStream(true)
        val environment = processBuilder.environment()
        val existingLibraryPath = environment["LD_LIBRARY_PATH"].orEmpty()
        environment["LD_LIBRARY_PATH"] = listOf(libraryDirectory.absolutePath, existingLibraryPath)
            .filter(String::isNotEmpty)
            .joinToString(File.pathSeparator)
        val process = processBuilder.start()
        val completed = process.waitFor(30, TimeUnit.SECONDS)
        if (!completed) {
            process.destroyForcibly()
            process.waitFor()
        }
        val output = process.inputStream.bufferedReader().use { it.readText() }

        assertTrue("$filename timed out", completed)
        assertEquals("$filename failed:\n$output", 0, process.exitValue())
        return output
    }
}
