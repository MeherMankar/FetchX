package dev.fetchx.browser

import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream
import org.junit.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class TabManagerExternalResponseTest {

    @Test
    fun `closes response body when it is not consumed`() {
        val body = object : ByteArrayInputStream(byteArrayOf(1)) {
            var wasClosed = false

            override fun close() {
                wasClosed = true
                super.close()
            }
        }

        closeExternalResponseBody(body)

        assertTrue(body.wasClosed)
    }

    @Test
    fun `logs and tolerates response body close failure`() {
        val body = object : InputStream() {
            override fun read(): Int = -1

            override fun close() {
                throw IOException("close failed")
            }
        }
        var loggedError: IOException? = null

        closeExternalResponseBody(body) { loggedError = it }

        assertEquals("close failed", loggedError?.message)
    }
}
