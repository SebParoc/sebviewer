package com.sebparoc.sviewer

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONObject
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit

/** One WebSocket connection to s-viewer-host. Callbacks run on a background thread. */
class RemoteClient(
    private val host: String,
    private val port: Int,
    private val pin: String,
    /** For the terminal section: the host sends no pictures then, and takes no keys for the screen. */
    private val terminal: Boolean,
    private val listener: Listener,
) {
    interface Listener {
        /** [terminal]: the host has the terminal section, which one from before 0.11 doesn't. */
        fun onHello(client: RemoteClient, name: String, terminal: Boolean)
        /** [bitmap] belongs to the listener until it gives it back with [recycle]. */
        fun onFrame(client: RemoteClient, bitmap: Bitmap, bytes: Int)
        fun onPong(client: RemoteClient, sentAt: Long)
        fun onClipboard(client: RemoteClient, text: String)
        fun onTerminal(client: RemoteClient, said: Said)
        /** The host refused with a reason of its own. */
        fun onRefused(client: RemoteClient, message: String)
        /** The connection ended or never came about; [cause] is null after a normal close. */
        fun onLost(client: RemoteClient, cause: Throwable?, response: Response?)
    }

    private val http = OkHttpClient.Builder()
        .pingInterval(20, TimeUnit.SECONDS)
        .connectTimeout(8, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.SECONDS)
        .build()
    private var ws: WebSocket? = null
    @Volatile private var closed = false
    /** Until the host says hello, anything but `auth` would end the connection. */
    @Volatile private var signedIn = false

    private val free = ArrayBlockingQueue<Bitmap>(4)
    private val opts = BitmapFactory.Options().apply { inMutable = true }

    fun connect() {
        val name = if (host.contains(":") && !host.startsWith("[")) "[$host]" else host
        val req = try {
            Request.Builder().url("ws://$name:$port/").build()
        } catch (e: IllegalArgumentException) {
            closed = true
            listener.onLost(this, e, null)
            return
        }
        ws = http.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                val auth = JSONObject().put("t", "auth").put("pin", pin)
                    .put("name", android.os.Build.MODEL ?: "Android")
                if (terminal) auth.put("only", "term")
                else auth.put("any_size", true) // the pictures' size may change at any time
                webSocket.send(auth.toString())
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                if (closed) return
                try {
                    val m = JSONObject(text)
                    when (m.optString("t")) {
                        "hello" -> {
                            signedIn = true
                            listener.onHello(this@RemoteClient, m.optString("name", "PC"), m.optInt("term") > 0)
                        }
                        "err" -> {
                            closed = true // the host closes next; that is not another failure
                            listener.onRefused(this@RemoteClient, m.optString("msg", "error"))
                        }
                        "pong" -> listener.onPong(this@RemoteClient, m.optLong("ts"))
                        "clip" -> listener.onClipboard(this@RemoteClient, m.optString("s"))
                        "term" -> Said.of(m)?.let { listener.onTerminal(this@RemoteClient, it) }
                    }
                } catch (e: Exception) {
                    Log.w(TAG, "bad message", e)
                }
            }

            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                val data = bytes.toByteArray()
                val bmp = if (closed) null else decode(data)
                webSocket.send(ACK)
                if (bmp != null) listener.onFrame(this@RemoteClient, bmp, data.size)
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = lost(t, response)

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                webSocket.close(1000, null)
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = lost(null, null)

            private fun lost(t: Throwable?, response: Response?) {
                signedIn = false
                if (closed) return
                closed = true
                listener.onLost(this@RemoteClient, t, response)
            }
        })
    }

    private fun decode(data: ByteArray): Bitmap? {
        opts.inBitmap = free.poll()
        if (opts.inBitmap != null) {
            try {
                BitmapFactory.decodeByteArray(data, 0, data.size, opts)?.let { return it }
            } catch (_: IllegalArgumentException) {
                // too small for this picture: its size changed
            }
            opts.inBitmap = null
        }
        return try { BitmapFactory.decodeByteArray(data, 0, data.size, opts) } catch (_: Exception) { null }
    }

    /** Nothing draws [bitmap] any more: the next picture can go into it. */
    fun recycle(bitmap: Bitmap) {
        free.offer(bitmap)
    }

    fun send(obj: JSONObject) {
        if (signedIn) ws?.send(obj.toString())
    }

    fun close() {
        closed = true
        signedIn = false
        ws?.close(1000, "bye")
        ws = null
        http.dispatcher.executorService.shutdown()
    }

    private companion object {
        const val TAG = "RemoteClient"
        val ACK = JSONObject().put("t", "ack").toString()
    }
}
