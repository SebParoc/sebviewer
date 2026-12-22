package com.sebparoc.sebviewer

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.EOFException
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException
import java.net.UnknownHostException

class TroubleTest {
    private fun of(t: Throwable?) = RemoteSession.trouble(t, null)

    @Test fun `each failure has its own words`() {
        assertEquals(Trouble.REFUSED, of(ConnectException("Failed to connect to /10.0.0.2:7788").apply { initCause(ConnectException("connect failed: ECONNREFUSED (Connection refused)")) }))
        assertEquals(Trouble.SILENT, of(SocketTimeoutException("failed to connect to /10.0.0.2 (port 7788) after 8000ms")))
        assertEquals(Trouble.NO_ROUTE, of(ConnectException("Failed to connect").apply { initCause(NoRouteToHostException("No route to host")) }))
        assertEquals(Trouble.NO_ROUTE, of(ConnectException("connect failed: ENETUNREACH (Network is unreachable)")))
        assertEquals(Trouble.UNKNOWN_NAME, of(UnknownHostException("Unable to resolve host \"fedra\"")))
        assertEquals(Trouble.ENDED, of(EOFException()))
        assertEquals(Trouble.ENDED, of(null))
    }
}
