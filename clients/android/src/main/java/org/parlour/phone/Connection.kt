package org.parlour.phone

import Gone
import Keep
import NotReady
import OtherProfile
import Phone
import Server
import StoppedByAdmin
import TransportError
import Unreachable
import pinOf
import serverOf
import withPin
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.Cache
import okhttp3.CacheControl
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
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

private val http = OkHttpClient.Builder().followRedirects(false).followSslRedirects(false)
    .connectTimeout(4, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS).build()
internal val wire = Json { ignoreUnknownKeys = true }

/** [http], keeping pictures between runs (D166). One for the app: OkHttp wants a cache's folder to itself. */
private var keeping: OkHttpClient? = null
private fun keeping(context: Context) = keeping ?: http.newBuilder().cache(Cache(context.cacheDir.resolve("pictures"), 100_000_000)).build().also { keeping = it }

/** Posters, covers, channel logos and programme icons. */
private fun isPicture(path: String) = listOf("/artwork", "/logo", "/icon").any { it in path }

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
    is HttpFailure -> error.reason ?: if (error.status == 412) OtherProfile().message!!
    else if (signedIn && error.status == 404) "That is no longer on the server."
    else if (signedIn && error.status == 409 && error.path.startsWith("profiles/")) "You already have a profile with that name."
    else if (signedIn && error.status == 409) "That changed somewhere else. Check it and try again."
    else when (error.status) {
        401 -> "Check your sign-in or profile PIN. Saved sign-ins may need renewing."
        429 -> "Too many attempts. Wait before trying again."
        else -> "Server returned ${error.status}. Check your server version and access."
    }
    is Gone, is OtherProfile -> error.message!!
    is IOException, is Unreachable -> "Server unavailable. Check your network and try again."
    else -> "Check the HTTPS address and server version."
}

/** [offline]: opened without the server, so nothing is sent and only downloads answer.
 *  [profile]: whose pages it serves. The server is told, and never answers as another's (D173). */
class Connection(val base: String, val token: String? = null, private val client: OkHttpClient = http, val offline: Boolean = false, val profile: String? = null) {
    /** The same sign-in, for the pages of [profile]. */
    fun of(profile: String?) = Connection(base, token, client, offline, profile)

    /** The server says the sign-in is on another profile. */
    internal var strayed by mutableStateOf(false)

    /** The profile's downloads. A TV has none. */
    internal var keep: Keep? = null

    /** The shared calls, for the screens that use them. */
    internal val phone by lazy { Phone("android", if (offline) "offline" else token, { if (playsFlac) "flac" else "" }, profile) { method, path, body, _ ->
        val ask = suspend { ask(method, path, body) }
        keep?.answer(method, path, ask.takeUnless { offline }) ?: ask()
    } }

    private suspend fun ask(method: String, path: String, body: String?): String {
        val answer = try { send(method, path, body) }
            catch (e: HttpFailure) { throw if (method == "HEAD" && e.status == 503) NotReady()
                else if (e.status == 412) OtherProfile()
                else if (path.startsWith("livetv/") && e.reason != null) TransportError(e.reason)
                else if (keep != null && e.status == 404) Gone()
                // A proxy answers, the server doesn't.
                else if (keep != null && e.status in 502..504 && e.reason == null) Unreachable() else e }
            catch (e: IOException) { throw if (keep != null) Unreachable() else e }
        return if (isPicture(path)) withContext(Dispatchers.Default) { Base64.encodeToString(lighter(answer), Base64.NO_WRAP) } else answer.decodeToString()
    }

    /** Artwork, from the device when the server can't give it. */
    internal suspend fun cover(path: String) = try { bytes(path) }
        catch (e: CancellationException) { throw e }
        catch (e: Exception) { keep?.saved(path)?.let { Base64.decode(it, Base64.DEFAULT) } ?: throw e }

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
        if (offline) throw IOException()
        val request = Request.Builder().url(origin(base) + "/api/v1/" + path)
        token?.let { request.header("Authorization", "Bearer $it") }
        profile?.let { request.header("X-Parlour-Profile", it) }
        if (!isPicture(path)) request.cacheControl(CacheControl.Builder().noStore().build())
        // OkHttp refuses a PUT or POST with no body at all.
        request.method(method, body?.toRequestBody("application/json".toMediaType()) ?: ByteArray(0).toRequestBody().takeIf { method in listOf("POST", "PUT", "PATCH") })
        // A channel's tuner can take the server 45 seconds.
        val patient = if (path.startsWith("livetv/") && "/playback-info" in path) client.newBuilder().readTimeout(60, TimeUnit.SECONDS).build() else client
        val call = patient.newCall(request.build())
        // Leaving, or having waited long enough, ends the call itself: it would hold its caller until then.
        suspendCancellableCoroutine { waiting ->
            waiting.invokeOnCancellation { call.cancel() }
            try { waiting.resume(call.execute().use {
                if (path == "playback/progress" && it.code == 409) throw StoppedByAdmin()
                if (it.code == 412) strayed = true
                if (!it.isSuccessful) throw HttpFailure(it.code, path, reason(it, path))
                it.body?.bytes() ?: byteArrayOf()
            }) } catch (e: Exception) { waiting.resumeWithException(e) }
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

/** Settings that are encrypted with a key Android keeps for this app. */
@Suppress("DEPRECATION")
internal fun sealed(context: Context, name: String) = EncryptedSharedPreferences.create(context, name,
    MasterKey.Builder(context).setKeyScheme(MasterKey.KeyScheme.AES256_GCM).build(),
    EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
    EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM)

class Accounts(private val store: android.content.SharedPreferences, private val client: OkHttpClient = http) {
    constructor(context: Context) : this(try { sealed(context, "servers") } catch (_: Exception) {
        // The key stayed behind on the old phone, or Android dropped it. Nothing can
        // read these sign-ins again, so they go, and the app asks for one.
        context.deleteSharedPreferences("servers")
        sealed(context, "servers")
    }, keeping(context))

    fun at(address: String, token: String? = null) = Connection(origin(address), token, client)

    fun names() = store.all.keys.sorted()
    fun forget(name: String) = store.edit().remove(name).apply()

    /** The identity of the server saved as [name]. */
    internal fun server(name: String) = store.getString(name, null)?.serverOf()
    internal fun pin(name: String, viewer: String) = store.getString(name, null)?.pinOf(viewer)
    /** Kept so a profile's downloads stay behind its PIN without the server (D135). */
    internal fun keepPin(name: String, viewer: String, pin: String) {
        store.getString(name, null)?.let { store.edit().putString(name, it.withPin(viewer, pin)).apply() }
    }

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
