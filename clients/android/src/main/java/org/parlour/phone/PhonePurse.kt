package org.parlour.phone

import Purse
import Relay
import android.content.Context
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.security.SecureRandom
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Reaches a wallet's relay and the recipients' servers (D53), and keeps the
 *  wallet's address under a key of Android's own. Never sends the sign-in. */
@Suppress("DEPRECATION")
internal class PhonePurse(private val context: Context, private val client: OkHttpClient = outside,
                          open: () -> android.content.SharedPreferences = { safe(context) }) : Purse {
    /** Null when Android can't open it: then no wallet can be connected, and the rest of the app works. */
    private val store by lazy { try { open() } catch (_: Exception) { null } }

    override suspend fun relay(address: String): Relay = suspendCancellableCoroutine { waiting ->
        val heard = Channel<String>(Channel.UNLIMITED)
        val socket = client.newWebSocket(Request.Builder().url(address).build(), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) = waiting.resume(object : Relay {
                override suspend fun send(text: String) { if (!webSocket.send(text)) throw IOException() }
                override suspend fun next() = heard.receive()
                override fun close() { webSocket.close(1000, null) }
            })
            override fun onMessage(webSocket: WebSocket, text: String) { heard.trySend(text) }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { heard.close(IOException()); webSocket.close(1000, null) }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                heard.close(IOException(t))
                if (waiting.isActive) waiting.resumeWithException(IOException(t))
            }
        })
        waiting.invokeOnCancellation { socket.cancel() }
    }

    override suspend fun fetch(address: String) = withContext(Dispatchers.IO) {
        client.newCall(Request.Builder().url(address).build()).execute().use {
            if (!it.isSuccessful || !it.request.isHttps) throw IOException()
            it.body!!.string()
        }
    }

    override fun random(size: Int) = ByteArray(size).also(SecureRandom()::nextBytes)
    override fun now() = System.currentTimeMillis() / 1000
    override fun load(name: String) = store?.getString(name, null)
    // Written before a payment is sent, so it waits for the disk.
    override fun store(name: String, text: String?) = store?.edit()?.apply { if (text == null) remove(name) else putString(name, text) }?.commit() == true
    override fun forget(prefix: String) { store?.run { edit().apply { all.keys.filter { it.startsWith(prefix) }.forEach(::remove) }.apply() } }

    private companion object {
        // Follows a server to another https address, never to http.
        val outside = OkHttpClient.Builder().followSslRedirects(false).connectTimeout(10, TimeUnit.SECONDS).readTimeout(20, TimeUnit.SECONDS)
            .pingInterval(20, TimeUnit.SECONDS).build()

        fun safe(context: Context) = EncryptedSharedPreferences.create(context, "wallets",
            MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV, EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM)
    }
}
