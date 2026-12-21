package org.parlour.phone

import Server
import StoppedByAdmin
import android.content.Context
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import parlour.api.*
import java.io.IOException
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

class HttpFailure(val status: Int) : Exception()

fun message(error: Throwable) = when (error) {
    is HttpFailure -> when (error.status) {
        401 -> "Check your sign-in or profile PIN. Saved sign-ins may need renewing."
        429 -> "Too many attempts. Wait before trying again."
        else -> "Server returned ${error.status}. Check your server version and access."
    }
    is IOException -> "Server unavailable. Check your network and try again."
    else -> "Check the HTTPS address and server version."
}

class Connection(val base: String, val token: String? = null, private val client: OkHttpClient = http) {
    suspend fun bytes(path: String, body: JsonObject? = null) = withContext(Dispatchers.IO) {
        val request = Request.Builder().url(origin(base) + "/api/v1/" + path)
        token?.let { request.header("Authorization", "Bearer $it") }
        body?.let { request.post(it.toString().toRequestBody("application/json".toMediaType())) }
        client.newCall(request.build()).execute().use {
            if (path == "playback/progress" && it.code == 409) throw StoppedByAdmin()
            if (!it.isSuccessful) throw HttpFailure(it.code)
            it.body?.bytes() ?: byteArrayOf()
        }
    }

    internal suspend inline fun <reified T> read(path: String, body: JsonObject? = null): T =
        wire.decodeFromString(bytes(path, body).decodeToString())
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

    suspend fun save(api: Connection) {
        val identity = at(api.base).read<ServerIdentity>("server/identity")
        val addresses = api.read<ServerAddresses>("server/addresses")
        val record = buildJsonObject {
            put("identity", wire.encodeToJsonElement(identity))
            put("addresses", wire.encodeToJsonElement(addresses))
            put("token", api.token)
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
