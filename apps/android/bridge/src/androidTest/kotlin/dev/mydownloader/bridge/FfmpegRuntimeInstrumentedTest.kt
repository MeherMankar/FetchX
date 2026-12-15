package dev.fetchx.bridge

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.TimeUnit

@RunWith(AndroidJUnit4::class)
class FfmpegRuntimeInstrumentedTest {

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

            val processBuilder = ProcessBuilder(executable.absolutePath, "-version")
                .redirectErrorStream(true)
            val environment = processBuilder.environment()
            val existingLibraryPath = environment["LD_LIBRARY_PATH"].orEmpty()
            environment["LD_LIBRARY_PATH"] = listOf(libraryDirectory.absolutePath, existingLibraryPath)
                .filter(String::isNotEmpty)
                .joinToString(File.pathSeparator)
            val process = processBuilder.start()
            val completed = process.waitFor(15, TimeUnit.SECONDS)
            if (!completed) {
                process.destroyForcibly()
                process.waitFor()
            }
            val output = process.inputStream.bufferedReader().use { it.readText() }

            assertTrue("$filename -version timed out", completed)
            assertEquals("$filename failed:\n$output", 0, process.exitValue())
            assertTrue(
                "$filename returned unexpected version output:\n$output",
                output.lineSequence().firstOrNull()?.startsWith(versionPrefix) == true,
            )
        }
    }
}
