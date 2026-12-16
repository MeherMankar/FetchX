package dev.fetchx.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import dev.fetchx.bridge.uniffi.CoreConfig
import dev.fetchx.bridge.uniffi.DownloadStatusDto
import dev.fetchx.bridge.uniffi.DownloadPriorityDto
import dev.fetchx.bridge.uniffi.DownloadService
import dev.fetchx.bridge.uniffi.YtDlpRuntime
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
            downloadSubtitles = false,
            subtitleLangs = "en",
            embedMetadata = false,
            embedSubtitles = false,
            sponsorBlockRemove = "",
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

    @Test
    fun androidBridgeDiscoversMergesAndPublishesMedia() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val root = File(context.filesDir, "native-ytdlp-e2e-${System.nanoTime()}").apply {
            check(mkdirs())
        }
        val downloads = File(root, "downloads").apply { check(mkdirs()) }
        val runtimeDirectory = File(root, "runtime").apply { check(mkdirs()) }
        val libraryDirectory = File(context.applicationInfo.nativeLibraryDir)
        val ffmpeg = File(libraryDirectory, "libfetchx_ffmpeg.so")
        val ffprobe = File(libraryDirectory, "libfetchx_ffprobe.so")
        val videoFixture = File(root, "fixture-video.mp4")
        val audioFixture = File(root, "fixture-audio.m4a")
        val destination = File(downloads, "fixture.mkv")

        runTool(
            libraryDirectory,
            ffmpeg.name,
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=64x64:r=10:d=0.4",
            "-an",
            "-c:v",
            "mpeg4",
            videoFixture.absolutePath,
        )
        runTool(
            libraryDirectory,
            ffmpeg.name,
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:duration=0.4",
            "-vn",
            "-c:a",
            "aac",
            audioFixture.absolutePath,
        )
        val directMerge = File(root, "direct-merge.mkv")
        runTool(
            libraryDirectory,
            ffmpeg.name,
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            videoFixture.absolutePath,
            "-i",
            audioFixture.absolutePath,
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c",
            "copy",
            "-f",
            "matroska",
            directMerge.absolutePath,
        )
        assertTrue("packaged FFmpeg could not merge the generated streams", directMerge.isFile)

        val runtime = object : YtDlpRuntime {
            override fun validateVersion() = "fixture-version"

            override fun run(
                arguments: List<String>,
                progressPath: String,
                cancelPath: String,
            ): String {
                val pathsIndex = arguments.indexOf("--paths")
                check(pathsIndex >= 0)
                val workspace = File(arguments[pathsIndex + 1].removePrefix("home:"))
                check(videoFixture.copyTo(File(workspace, "native-stream-0.mp4"), true).exists())
                check(audioFixture.copyTo(File(workspace, "native-stream-1.m4a"), true).exists())
                return ""
            }

            override fun discoverFormats(url: String) =
                """{"title":"Fixture video","extractor_key":"generic","formats":[{"format_id":"137","ext":"mp4","height":1080,"vcodec":"avc1.640028","acodec":"none","filesize":1234}]}"""

            override fun reportFailure(diagnosticCode: String) = Unit
        }
        val config = CoreConfig(
            databasePath = File(root, "fetchx.db").absolutePath,
            downloadsDir = downloads.absolutePath,
            runtimeDir = runtimeDirectory.absolutePath,
            ytDlpExecutablePath = null,
            downloadSubtitles = false,
            subtitleLangs = "en",
            embedMetadata = false,
            embedSubtitles = false,
            sponsorBlockRemove = "",
            ffmpegExecutablePath = ffmpeg.absolutePath,
            ffprobeExecutablePath = ffprobe.absolutePath,
            ffmpegLibraryDirectory = libraryDirectory.absolutePath,
        )

        System.loadLibrary("jnidispatch")
        System.loadLibrary("fetchx_android_bridge")
        val service = DownloadService(config, runtime)
        try {
            val url = "https://example.test/video"
            val format = service.discoverMediaFormats(url).single()
            assertEquals("137+bestaudio/137", format.formatId)

            val id = service.addMediaDownload(
                url,
                destination.name,
                destination.absolutePath,
                DownloadPriorityDto.NORMAL,
                format.formatId,
                null,
            )
            service.resumeQueueDispatch()

            var status = service.getDownload(id)?.status
            for (attempt in 0 until 120) {
                if (status == DownloadStatusDto.COMPLETED || status == DownloadStatusDto.FAILED) {
                    break
                }
                Thread.sleep(250)
                status = service.getDownload(id)?.status
            }
            assertEquals(
                "download failed: ${service.getDownload(id)?.errorMessage}",
                DownloadStatusDto.COMPLETED,
                status,
            )
            assertTrue("final media file was not published", destination.isFile && destination.length() > 0)

            val probe = runTool(
                libraryDirectory,
                ffprobe.name,
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "csv=p=0",
                destination.absolutePath,
            )
            assertTrue("final media has no video stream: $probe", "video" in probe)
            assertTrue("final media has no audio stream: $probe", "audio" in probe)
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
