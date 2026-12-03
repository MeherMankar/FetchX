package dev.fetchx.app

import android.os.SystemClock
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import dev.fetchx.bridge.BridgeInitializer
import dev.fetchx.core.download.DownloadState
import dev.fetchx.core.download.DownloadPriority
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.security.MessageDigest

@RunWith(AndroidJUnit4::class)
class Phase30DownloadRecoveryInstrumentedTest {

    @Test
    fun activeDirectHttpDownloadResumesAfterAppProcessRestart() = runBlocking(Dispatchers.IO) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val marker = File(context.filesDir, MARKER_NAME)
        when (InstrumentationRegistry.getArguments().getString("phase")) {
            "prepare" -> prepareInterruptedDownload(context.filesDir, marker)
            "verify" -> verifyRecoveredDownload(marker)
            else -> throw AssertionError("Instrumentation phase must be prepare or verify")
        }
    }

    private suspend fun prepareInterruptedDownload(filesDir: File, marker: File) {
        assertFalse("Remove stale marker data before prepare", marker.exists())
        val fixtureUrl = InstrumentationRegistry.getArguments()
            .getString("fixtureUrl")
            ?.takeIf(String::isNotBlank)
            ?: throw AssertionError("Missing local HTTP fixture URL")
        val downloadRoot = InstrumentationRegistry.getInstrumentation().targetContext
            .getExternalFilesDir(null)
            ?: File(filesDir, "downloads")
        val destination = File(downloadRoot, OUTPUT_NAME)
        assertFalse("Isolated test destination must start clean", destination.exists())

        val payload = deterministicPayload()
        val repository = requireNotNull(BridgeInitializer.repositoryOrNull()) {
            "FetchX Application did not initialize the Rust bridge"
        }
        repository.awaitInitialSnapshot()
        val downloadId = repository.addDownload(
            url = fixtureUrl,
            fileName = OUTPUT_NAME,
            destinationPath = destination.absolutePath,
            priority = DownloadPriority.NORMAL,
        )

        val deadline = SystemClock.elapsedRealtime() + PREPARE_TIMEOUT_MS
        while (SystemClock.elapsedRealtime() < deadline) {
            val item = repository.getDownload(downloadId)
                ?: throw AssertionError("New test download disappeared")
            val active = item.state as? DownloadState.Active
            val partial = File("${destination.absolutePath}.part")
            if (
                active != null &&
                active.downloadedBytes > 0 &&
                partial.isFile &&
                partial.length() in 1L until payload.size.toLong()
            ) {
                marker.writeText(
                    JSONObject()
                        .put("downloadId", downloadId)
                        .put("destination", destination.absolutePath)
                        .put("expectedBytes", payload.size)
                        .put("expectedSha256", sha256(payload))
                        .put("partialBytes", partial.length())
                        .put("persistedBytes", active.downloadedBytes)
                        .toString(),
                )
                while (true) delay(60_000)
            }
            if (item.state is DownloadState.Failed) {
                throw AssertionError("Initial Android HTTP transfer failed: ${item.state}")
            }
            delay(POLL_INTERVAL_MS)
        }
        throw AssertionError("Android transfer did not persist partial progress in time")
    }

    private suspend fun verifyRecoveredDownload(marker: File) {
        assertTrue("Prepare phase marker is missing after app restart", marker.isFile)
        val state = JSONObject(marker.readText())
        val downloadId = state.getString("downloadId")
        val destination = File(state.getString("destination"))
        val expectedBytes = state.getInt("expectedBytes")
        val expectedSha256 = state.getString("expectedSha256")
        val partialBytes = state.getLong("partialBytes")
        val persistedBytes = state.getLong("persistedBytes")
        assertTrue(partialBytes in 1L until expectedBytes.toLong())
        assertTrue(persistedBytes > 0)

        val repository = requireNotNull(BridgeInitializer.repositoryOrNull()) {
            "FetchX Application did not initialize the Rust bridge after restart"
        }
        repository.awaitInitialSnapshot()
        val deadline = SystemClock.elapsedRealtime() + VERIFY_TIMEOUT_MS
        while (SystemClock.elapsedRealtime() < deadline) {
            val item = repository.getDownload(downloadId)
                ?: throw AssertionError("Interrupted download disappeared from SQLite")
            when (val current = item.state) {
                is DownloadState.Completed -> {
                    val bytes = destination.readBytes()
                    assertEquals(expectedBytes.toLong(), bytes.size.toLong())
                    assertEquals(expectedBytes.toLong(), current.totalBytes)
                    assertEquals(destination.canonicalFile, File(current.destinationPath).canonicalFile)
                    assertEquals(expectedSha256, sha256(bytes))
                    repository.removeDownload(downloadId, deleteFile = false)
                    assertTrue("Completed test output cleanup failed", destination.delete())
                    val partial = File("${destination.absolutePath}.part")
                    assertTrue("Partial test output cleanup failed", !partial.exists() || partial.delete())
                    assertTrue("Recovery marker cleanup failed", marker.delete())
                    return
                }
                is DownloadState.Failed ->
                    throw AssertionError("Recovered Android HTTP transfer failed: ${current.reason}")
                else -> delay(POLL_INTERVAL_MS)
            }
        }
        val current = repository.getDownload(downloadId)
        throw AssertionError("Recovered transfer did not complete; last state=${current?.state}")
    }

    private fun deterministicPayload(): ByteArray =
        ByteArray(PAYLOAD_BYTES) { index -> (index % 251).toByte() }

    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256")
            .digest(bytes)
            .joinToString("") { byte -> "%02x".format(byte) }

    companion object {
        const val MARKER_NAME = "phase30-http-recovery.json"
        const val OUTPUT_NAME = "phase30-http-recovery.bin"
        const val PAYLOAD_BYTES = 3 * 1024 * 1024
        private const val PREPARE_TIMEOUT_MS = 60_000L
        private const val VERIFY_TIMEOUT_MS = 90_000L
        private const val POLL_INTERVAL_MS = 100L
    }
}
