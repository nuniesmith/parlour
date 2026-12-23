package org.parlour.phone

import NotReady
import Phone
import Server
import StoppedByAdmin
import TransportError
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.RequestBody.Companion.toRequestBody
import parlour.api.*
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.OutputStream
import java.util.concurrent.TimeUnit

private val http = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false)
    .connectTimeout(4, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS).build()
internal val wire = Json { ignoreUnknownKeys = true }

fun origin(input: String): String {
    val url = input.trim().toHttpUrlOrNull()
    require(url != null && url.isHttps && url.username.isEmpty() && url.password.isEmpty() &&
        url.encodedPath == "/" && url.query == null && url.fragment == null) { "Enter an HTTPS server address" }
    return url.toString().trimEnd('/')
}

/** [reason]: the server's own words, where they name a limit, what isn't set up (D125)
 *  or why a channel can't play (D126). */
class HttpFailure(val status: Int, val path: String = "", val reason: String? = null) : Exception()

/** [signedIn]: the server is known, so a 404 is about what was asked for. */
fun message(error: Throwable, signedIn: Boolean = false) = when (error) {
    is HttpFailure -> error.reason ?: if (signedIn && error.status == 404) "That is no longer on the server."
    else if (signedIn && error.status == 409 && error.path.startsWith("profiles/")) "You already have a profile with that name."
    else if (signedIn && error.status == 409) "That changed somewhere else. Check it and try again."
    else when (error.status) {
        401 -> "Check your sign-in or profile PIN. Saved sign-ins may need renewing."
        429 -> "Too many attempts. Wait before trying again."
        else -> "Server returned ${error.status}. Check your server version and access."
    }
    is IOException -> "Server unavailable. Check your network and try again."
    else -> "Check the HTTPS address and server version."
}

class Connection(val base: String, val token: String? = null, private val client: OkHttpClient = http) {
    /** The shared calls, for the screens that use them. */
    internal val phone by lazy { Phone("android", token) { method, path, body, _ ->
        val answer = try { send(method, path, body) }
            catch (e: HttpFailure) { throw if (method == "HEAD" && e.status == 503) NotReady()
                else if (path.startsWith("livetv/") && e.reason != null) TransportError(e.reason) else e }
        if (listOf("/artwork", "/logo", "/icon").any { it in path }) withContext(Dispatchers.Default) { Base64.encodeToString(lighter(answer), Base64.NO_WRAP) } else answer.decodeToString()
    } }

    /** A picture from outside the server, asked for without the sign-in. */
    suspend fun picture(address: String) = withContext(Dispatchers.IO) {
        val url = address.toHttpUrlOrNull()?.takeIf { it.isHttps } ?: throw IOException()
        client.newCall(Request.Builder().url(url).build()).execute().use {
            if (!it.isSuccessful) throw HttpFailure(it.code)
            it.body?.bytes() ?: byteArrayOf()
        }
    }

    suspend fun bytes(path: String, body: JsonObject? = null) = send(if (body == null) "GET" else "POST", path, body?.toString())

    private suspend fun send(method: String, path: String, body: String?) = withContext(Dispatchers.IO) {
        val request = Request.Builder().url(origin(base) + "/api/v1/" + path)
        token?.let { request.header("Authorization", "Bearer $it") }
        // OkHttp refuses a PUT or POST with no body at all.
        request.method(method, body?.toRequestBody("application/json".toMediaType()) ?: ByteArray(0).toRequestBody().takeIf { method in listOf("POST", "PUT", "PATCH") })
        // A channel's tuner can take the server 45 seconds.
        val patient = if (path.startsWith("livetv/") && "/playback-info" in path) client.newBuilder().readTimeout(60, TimeUnit.SECONDS).build() else client
        patient.newCall(request.build()).execute().use {
            if (path == "playback/progress" && it.code == 409) throw StoppedByAdmin()
            if (!it.isSuccessful) throw HttpFailure(it.code, path, reason(it, path))
            it.body?.bytes() ?: byteArrayOf()
        }
    }

    internal suspend inline fun <reified T> read(path: String, body: JsonObject? = null): T =
        wire.decodeFromString(bytes(path, body).decodeToString())
}

private fun reason(answer: Response, path: String): String? {
    if (answer.code == 401 || answer.code == 429 || answer.code == 500 || !(path.startsWith("requests") || path.startsWith("discover/") || path.startsWith("livetv/") && answer.code != 404)) return null
    return try { ((wire.parseToJsonElement(answer.body!!.string()) as? JsonObject)?.get("error") as? JsonObject)?.get("message")?.jsonPrimitive?.contentOrNull }
        catch (_: IllegalArgumentException) { null } // Not JSON: a proxy's own page.
}

/** A picture at no less than [size] px across, where it has that: podcast artwork can be 3000. */
internal fun decoded(bytes: ByteArray, size: Int = 600): Bitmap? =
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = Integer.highestOneBit((width(bytes) / size).coerceAtLeast(1)) })

/** The shorter side, in px. */
private fun width(bytes: ByteArray) = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    .also { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, it) }.run { minOf(outWidth, outHeight) }

/** The lock screen's picture crosses to another process, which takes little at
 *  a time, and is unpacked there: a small file can still be 3000 px. */
internal fun lighter(bytes: ByteArray): ByteArray = if (bytes.size <= 200_000 && width(bytes) < 800) bytes
    else decoded(bytes, 400)?.let { picture -> ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray() } ?: bytes

/** Where an episode's file is. One the server doesn't have redirects to its
 *  publisher, which is asked over HTTPS even when the feed says HTTP (D123).
 *  Blocks; it runs on the player's loading thread. */
internal fun episodeFile(stream: String, client: OkHttpClient = http): String =
    client.newCall(Request.Builder().url(stream).head().build()).execute().use { answer ->
        val away = if (answer.isRedirect) answer.header("Location")?.let(answer.request.url::resolve) else null
        (away?.newBuilder()?.apply { if (away.scheme == "http") { scheme("https"); if (away.port == 80) port(443) } }?.build() ?: return stream).toString()
    }

/** Copies [url] with a web sign-in's [cookie]. [into] is opened only once the
 *  server has answered with the file. */
internal suspend fun download(url: String, cookie: String?, client: OkHttpClient = http, into: () -> OutputStream) = withContext(Dispatchers.IO) {
    val request = Request.Builder().url(url)
    cookie?.let { request.header("Cookie", it) }
    client.newCall(request.build()).execute().use { answer ->
        if (answer.code != 200) throw HttpFailure(answer.code)
        val from = answer.body!!.byteStream()
        into().use { to ->
            val part = ByteArray(64 * 1024)
            while (true) {
                ensureActive()
                val size = from.read(part)
                if (size < 0) break
                to.write(part, 0, size)
            }
        }
    }
}

@Suppress("DEPRECATION")
class Accounts(private val store: android.content.SharedPreferences, private val client: OkHttpClient = http) {
    constructor(context: Context) : this(EncryptedSharedPreferences.create(context, "servers",
        MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
        EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
        EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM))

    fun at(address: String, token: String? = null) = Connection(origin(address), token, client)

    fun names() = store.all.keys.sorted()
    fun forget(name: String) = store.edit().remove(name).apply()

    /** Whether to offer the web admin (D120). It only shows the button: the
     *  token is never an admin. Older records don't say, so they offer it too. */
    fun admin(name: String) = store.getString(name, null)
        ?.let { wire.parseToJsonElement(it).jsonObject["admin"]?.jsonPrimitive?.booleanOrNull } ?: true

    suspend fun save(api: Connection, admin: Boolean) {
        val identity = at(api.base).read<ServerIdentity>("server/identity")
        val addresses = api.read<ServerAddresses>("server/addresses")
        val record = buildJsonObject {
            put("identity", wire.encodeToJsonElement(identity))
            put("addresses", wire.encodeToJsonElement(addresses))
            put("token", api.token)
            put("admin", admin)
        }
        store.edit().putString(api.base, record.toString()).apply()
    }

    suspend fun connect(name: String, failed: Set<String> = emptySet()): Connection {
        val record = wire.parseToJsonElement(store.getString(name, null) ?: throw IOException()).jsonObject
        val server = Server(wire.decodeFromJsonElement(record.getValue("identity")),
            wire.decodeFromJsonElement(record.getValue("addresses")), name)
        val address = server.resolve(failed) { endpoint ->
            try {
                if (origin(endpoint) in failed) null else at(endpoint).read<ServerIdentity>("server/identity")
            } catch (_: IOException) { null }
            catch (_: HttpFailure) { null }
            catch (_: IllegalArgumentException) { null }
        } ?: throw IOException()
        return at(address, record.getValue("token").jsonPrimitive.content)
    }
}
