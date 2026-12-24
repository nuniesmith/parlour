import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.*
import parlour.api.*

/** The app's download folder. Every path is inside it. The native side implements it. */
interface KeptFiles {
    fun folders(): List<String>
    fun read(path: String): String?
    /** A null [text] removes the file, or the folder with all it holds. */
    fun write(path: String, text: String?): Boolean
    fun has(path: String): Boolean
    /** Fetches [url], also while the app is away. The file appears at [path] only once its SHA-256
     *  matches. Does nothing while that path is being fetched, or when its folder is gone. */
    fun fetch(path: String, url: String, sha256: String)
    /** Bytes fetched so far, or -1 when nothing is fetching that path. */
    fun arrived(path: String): Long
    fun cancel(folder: String)
    /** Calls back once it knows what an earlier run of the app left fetching. */
    fun whenReady(done: () -> Unit)
}

@Serializable internal data class KeptFile(val name: String, val sha256: String, val bytes: Long, val startMs: Long)

/** One version of a book or an episode: its files, and the server's [answers] its page needs. */
@Serializable internal data class Copy(val version: String, val files: List<KeptFile>, val answers: List<String> = emptyList()) {
    val bytes get() = files.distinctBy { it.sha256 }.sumOf { it.bytes }
}

/** [copy] can be played. [coming] is being fetched, and replaces it once it is whole. */
@Serializable internal data class Kept(val id: String, val episode: Boolean, val title: String, val by: String,
    val copy: Copy? = null, val coming: Copy? = null, val wanted: Boolean = true)

/** Whose downloads these are: one profile's on one server. [address] names the saved sign-in. */
@Serializable internal data class Owner(val server: String, val viewer: String, val name: String, val hasPin: Boolean, val address: String) {
    val folder get() = "$server-$viewer"
}

@Serializable private data class Shelf(val owner: Owner, val kept: List<Kept> = emptyList())

/** The last known place in a book or an episode, and when. [sent]: the server has it. */
@Serializable internal data class Place(val id: String, val episode: Boolean, val position: Long, val finished: Boolean, val at: Long, val sent: Boolean)

/** A listen the server didn't hear about (API-AUDIO §7.4). */
@Serializable internal data class Listen(val id: String, val item: String, val episode: Boolean, val started: Long, val ended: Long,
    val from: Long, val to: Long, val length: Long, val listened: Long)

@Serializable private data class Heard(val places: List<Place> = emptyList(), val listens: List<Listen> = emptyList())

private val wire = Json { ignoreUnknownKeys = true }

/** Everyone with downloads on this device, for listening without the server. */
internal fun KeptFiles.owners() = folders().mapNotNull { folder ->
    read("$folder/$SHELF")?.let { runCatching { wire.decodeFromString<Shelf>(it) }.getOrNull() }
        ?.takeIf { shelf -> shelf.kept.any { it.copy != null } }?.owner
}

/** Removes everything kept from [server], for every profile. */
internal fun KeptFiles.forget(server: String) = folders().filter { it.startsWith("$server-") }.forEach { cancel(it); write(it, null) }

/** A saved sign-in also keeps a profile's PIN, so its downloads stay behind it without the server. */
internal fun String.withPin(viewer: String, pin: String): String {
    if (pin.isEmpty()) return this
    val record = Json.parseToJsonElement(this).jsonObject
    return JsonObject(record + ("pins" to JsonObject(record["pins"]?.jsonObject.orEmpty() + (viewer to JsonPrimitive(pin))))).toString()
}
internal fun String.pinOf(viewer: String) = Json.parseToJsonElement(this).jsonObject["pins"]?.jsonObject?.get(viewer)?.jsonPrimitive?.contentOrNull
internal fun String.serverOf() = serverId(Json.parseToJsonElement(this).jsonObject.getValue("identity"))

/** One profile's downloads, and what it heard while the server was out of reach (API-AUDIO §7).
 *  [client] is the server's name for this kind of device, which decides the formats. */
class Keep internal constructor(private var api: Phone, private val files: KeptFiles, owner: Owner, private var origin: String,
                                private val scope: CoroutineScope, private val client: String = "ios", private val now: () -> Long = ::wallClock) {
    internal var owner = owner
        private set
    private val folder = owner.folder
    private val jobs = SupervisorJob(scope.coroutineContext[Job])
    internal var kept by mutableStateOf(files.read("$folder/$SHELF")?.let { wire.decodeFromString<Shelf>(it).kept }.orEmpty())
        private set
    private var heard = files.read("$folder/$HEARD")?.let { wire.decodeFromString<Heard>(it) } ?: Heard()
    private val got = mutableStateMapOf<String, Long>()
    private val notes = mutableStateMapOf<String, String>()
    private val changed = mutableStateListOf<String>()
    private val working = mutableMapOf<String, Job>()
    private val sending = Mutex()
    /** The item whose answers are being collected, which a kept answer must not stand in for. */
    private var collecting: String? = null

    init {
        // The name, PIN and address can have changed since.
        if (kept.isNotEmpty()) save()
        files.whenReady { kept.filter { it.wanted }.forEach { work(it.id) } }
    }

    /** After signing in again: the server's address, the sign-in and the profile's name or PIN can differ. */
    internal fun reach(api: Phone, owner: Owner, origin: String) {
        this.api = api; this.owner = owner; this.origin = origin
        if (kept.isNotEmpty()) save()
    }

    /** Stops following the downloads, before another [Keep] does. What is being fetched goes on. */
    fun close() = jobs.cancel()

    internal fun find(id: String) = kept.find { it.id == id }

    internal fun download(id: String, episode: Boolean, title: String, by: String) {
        if (working[id]?.isActive == true) return
        notes.remove(id)
        val before = find(id)
        kept = if (before == null) kept + Kept(id, episode, title, by) else kept.map { if (it.id == id) it.copy(wanted = true) else it }
        save()
        work(id)
    }

    /** Stops an update or removes a download that never finished. */
    internal fun cancel(id: String) {
        val item = find(id) ?: return
        if (item.copy == null) { remove(id); return }
        working.remove(id)?.cancel(); got.remove(id); notes.remove(id)
        files.cancel("$folder/$id")
        drop(item, item.coming, item.copy)
        change(id) { it.copy(coming = null, wanted = false) }
    }

    internal fun remove(id: String) {
        working.remove(id)?.cancel(); got.remove(id); notes.remove(id); changed.remove(id)
        files.cancel("$folder/$id")
        files.write("$folder/$id", null)
        kept = kept.filter { it.id != id }
        save()
    }

    /** What to say of a download, in a few words. */
    internal fun line(item: Kept): String {
        val note = notes[item.id]
        val copy = item.copy
        return when {
            item.wanted && note != null -> note
            item.wanted -> {
                val all = item.coming?.bytes ?: 0
                if (all > 0) "Downloading ${((got[item.id] ?: 0) * 100 / all).coerceIn(0, 100)}% of ${size(all)}" else "Preparing…"
            }
            note != null -> note
            copy == null -> "Not finished"
            item.id in changed -> "On this device · ${size(copy.bytes)}. The server has a newer version."
            else -> "On this device · ${size(copy.bytes)}"
        }
    }

    internal fun hasNewer(id: String) = id in changed

    /** The part of a download that has arrived, or null when none is running. */
    internal fun part(item: Kept) = item.coming?.takeIf { item.wanted && it.bytes > 0 }?.let { ((got[item.id] ?: 0).toFloat() / it.bytes).coerceIn(0f, 1f) }

    /** [book] as it plays from this phone, at [book]'s own place, or null when it isn't downloaded. */
    internal fun local(book: Book, episode: Episode? = null): Book? {
        val item = find(book.id) ?: return null
        val copy = item.copy ?: return null
        val own = if (episode == null) try { wire.decodeFromString<Book>(files.read(answer(item, copy, detail(item))) ?: return null) } catch (_: Exception) { return null }
            else book
        return own.copy(progress = book.progress, tracks = copy.files.map { Track(it.startMs, path(item, it)) })
    }

    /** Sends one request, or answers it from what is kept. A null [send]: the app is offline on purpose.
     *  With a kept answer at hand, a slow server isn't waited for. */
    suspend fun answer(method: String, path: String, send: (suspend () -> String)?): String {
        val item = if (method == "GET") kept.find { it.id != collecting && it.copy?.answers?.contains(path) == true } else null
        if (item == null) {
            val fresh = (send ?: throw Unreachable())()
            placed(method, path, fresh)
            return fresh
        }
        val fresh = if (send == null) null else try { withTimeoutOrNull(5000) { send() } } catch (_: Unreachable) { null }
        val copy = find(item.id)?.copy
        if (fresh == null) {
            val text = copy?.let { files.read(answer(item, it, path)) } ?: throw Unreachable()
            val place = heard.places.find { it.id == item.id }
            if (path != detail(item) || place == null) return text
            return JsonObject(Json.parseToJsonElement(text).jsonObject + ("progress" to buildJsonObject {
                put("position_ms", place.position); put("finished", place.finished)
            })).toString()
        }
        if (path == detail(item)) {
            if (heard.places.none { it.id == item.id && !it.sent }) Json.parseToJsonElement(fresh).jsonObject["progress"]?.let { reached(item.id, item.episode, it) }
        } else if (copy != null && path in copy.answers && fresh != files.read(answer(item, copy, path))) files.write(answer(item, copy, path), fresh)
        return fresh
    }

    /** What is kept of an answer, without asking the server. */
    internal fun saved(path: String) = kept.firstNotNullOfOrNull { item -> item.copy?.takeIf { path in it.answers }?.let { files.read(answer(item, it, path)) } }

    /** Notes where the server says a book is now, after a write. */
    private fun placed(method: String, path: String, answer: String) {
        val parts = path.split('/')
        if (method != "PUT" && method != "DELETE" || parts.size != 3 || parts[2] != "progress") return
        val episode = parts[0] == "podcast-episodes"
        if (method == "PUT") reached(parts[1], episode, Json.parseToJsonElement(answer))
        else put(Place(parts[1], episode, 0, false, now(), true))
    }

    private fun reached(id: String, episode: Boolean, progress: JsonElement) {
        val known = progress as? JsonObject ?: return
        put(Place(id, episode, known.getValue("position_ms").jsonPrimitive.long, known["finished"]?.jsonPrimitive?.booleanOrNull == true, now(), true))
    }

    private fun put(place: Place): Boolean {
        // Of what the server has, only downloads need a place here.
        val places = heard.places.filter { it.id != place.id && (!it.sent || find(it.id) != null) }
        return record(heard.copy(places = if (place.sent && find(place.id) == null) places else places + place))
    }

    /** Before the server is told, so the place survives whatever happens next. */
    internal fun at(id: String, episode: Boolean, position: Long, finished: Boolean) = put(Place(id, episode, position, finished, now(), false))

    internal fun listened(listen: Listen) = record(heard.copy(listens = heard.listens.filter { it.id != listen.id } + listen))

    private fun record(next: Heard): Boolean {
        if (next == heard) return true
        heard = next
        return files.write("$folder/$HEARD", wire.encodeToString(next))
    }

    /** Sends what was heard while away. Throws when the server can't be reached; nothing is lost then. */
    suspend fun push() = sending.withLock {
        while (true) {
            val places = heard.places.filter { !it.sent }.take(100)
            if (places.isEmpty()) break
            val answers = api.replay(places)
            places.zip(answers).forEach { (sent, result) ->
                // The listener may have moved on while it was sent.
                if (sent !in heard.places) return@forEach
                val now = result.progress
                put(if (now == null) sent.copy(position = if (result.status == "stale") 0 else sent.position, sent = true)
                    else sent.copy(position = now.positionMs, finished = now.finished, sent = true))
            }
        }
        while (true) {
            val listens = heard.listens.take(100)
            if (listens.isEmpty()) break
            api.upload(listens)
            record(heard.copy(listens = heard.listens - listens.toSet()))
        }
    }

    /** Looks for newer versions, and drops what this profile can no longer reach (API-AUDIO §7.2). */
    suspend fun check() = kept.filter { it.copy != null && !it.wanted }.forEach { item ->
        try {
            val manifest = api.manifest(item.id, item.episode)
            if (manifest.downloadable && manifest.version != item.copy?.version) { if (item.id !in changed) changed.add(item.id) }
            else if (manifest.downloadable) changed.remove(item.id)
        } catch (_: Gone) { remove(item.id) }
    }

    private fun work(id: String) { working[id] = scope.launch(jobs) { try { fetch(id) } catch (e: CancellationException) { throw e } catch (e: Exception) {
        stop(id, (e as? TransportError)?.message ?: "Could not download this. Try again.")
    } } }

    private suspend fun fetch(id: String) {
        var tries = 0
        var asked = false
        while (true) {
            if (whole(id)) return
            val item = find(id) ?: return
            val manifest = try { api.manifest(id, item.episode) }
                catch (_: Unreachable) { notes[id] = "Waiting for the server"; delay(15_000); continue }
            if (!manifest.downloadable) {
                if (manifest.reason == "not_downloaded" && !asked) {
                    try { api.fetch(id) } catch (_: Unreachable) { notes[id] = "Waiting for the server"; delay(15_000); continue }
                    asked = true
                    continue
                }
                val note = when (manifest.reason) {
                    "converting" -> "The server is converting this for this device"
                    "downloading" -> "The server is getting this episode first"
                    else -> null
                }
                if (note == null) { stop(id, when (manifest.reason) {
                    "not_downloaded" -> "The server could not get this episode from its publisher. Try again later."
                    "conversion_failed" -> "The server could not convert this for this device."
                    "changing" -> "Its files are changing on the server. Try again after the next scan."
                    else -> "Its files are not available right now."
                }); return }
                notes[id] = note
                delay(5000); continue
            }
            notes.remove(id)
            val coming = Copy(requireNotNull(manifest.version), manifest.files.map { KeptFile(it.name, it.sha256, it.sizeBytes, it.startMs) })
            if (item.coming?.version != coming.version) {
                drop(item, item.coming, item.copy)
                val answers = collect(item, coming)
                change(id) { it.copy(coming = coming.copy(answers = answers)) }
            }
            manifest.files.zip(coming.files).forEach { (from, file) ->
                val path = path(item, file)
                if (!files.has(path)) files.fetch(path, origin + from.url, file.sha256)
            }
            while (true) {
                got[id] = coming.files.distinctBy { it.sha256 }.sumOf { file ->
                    val path = path(item, file)
                    if (files.has(path)) file.bytes else files.arrived(path).coerceAtLeast(0)
                }
                if (whole(id)) return
                if (coming.files.none { files.arrived(path(item, it)) >= 0 }) break
                delay(500)
            }
            // Its address ran out, or the file changed meanwhile: a new manifest says.
            if (++tries == 3) { stop(id, "Could not download this. Check the connection and the free space, then try again."); return }
            delay(1000)
        }
    }

    /** Takes over the version that was coming, once every file is here. */
    private fun whole(id: String): Boolean {
        val item = find(id) ?: return false
        val coming = item.coming ?: return false
        if (coming.files.any { !files.has(path(item, it)) }) return false
        got.remove(id); notes.remove(id); changed.remove(id)
        change(id) { it.copy(copy = coming, coming = null, wanted = false) }
        drop(item, item.copy, coming)
        return true
    }

    private fun stop(id: String, why: String) {
        notes[id] = why
        change(id) { it.copy(wanted = false) }
    }

    /** What its page asks the server for, so the page also opens without it. Only the first must be there. */
    private suspend fun collect(item: Kept, copy: Copy): List<String> {
        collecting = item.id
        try {
            val first = detail(item)
            val text = api.text(first)
            val about = Json.parseToJsonElement(text).jsonObject
            val paths = if (item.episode) listOfNotNull(about["artwork_url"]?.jsonPrimitive?.contentOrNull?.removePrefix("/api/v1/"), "podcast-episodes/${item.id}/chapters")
                else listOfNotNull("items/${item.id}/artwork/poster?v=w300".takeIf { about["has_cover"]?.jsonPrimitive?.booleanOrNull == true }, "audiobooks/${item.id}/bookmarks")
            val all = copy.copy(answers = listOf(first) + paths)
            if (!files.write(answer(item, all, first), text)) throw TransportError("Could not save to this device. Check its free space.")
            about["progress"]?.let { if (heard.places.none { it.id == item.id }) reached(item.id, item.episode, it) }
            paths.forEach { path ->
                try { files.write(answer(item, all, path), api.text(path)) } catch (e: CancellationException) { throw e } catch (_: Exception) {}
            }
            return all.answers
        } finally { collecting = null }
    }

    private fun detail(item: Kept) = (if (item.episode) "podcast-episodes/" else "audiobooks/") + item.id + "?client=$client"

    /** Named by its content, so a changed book fetches only the files that changed. */
    private fun path(item: Kept, file: KeptFile) = "$folder/${item.id}/${file.sha256}.${file.name.substringAfterLast('.', "bin").lowercase()}"

    private fun answer(item: Kept, copy: Copy, path: String) = "$folder/${item.id}/${copy.version.take(16)}-${copy.answers.indexOf(path)}"

    /** Removes what [old] has and [stays] doesn't. */
    private fun drop(item: Kept, old: Copy?, stays: Copy?) {
        fun all(copy: Copy?) = copy?.let { of -> of.files.map { path(item, it) } + of.answers.map { answer(item, of, it) } }.orEmpty()
        (all(old) - all(stays).toSet()).forEach { files.write(it, null) }
    }

    private fun change(id: String, how: (Kept) -> Kept) { kept = kept.map { if (it.id == id) how(it) else it }; save() }

    private fun save() { files.write("$folder/$SHELF", wire.encodeToString(Shelf(owner, kept))) }
}

private const val SHELF = "kept.json"
private const val HEARD = "heard.json"

/** "840 kB", "312 MB" or "1.2 GB" */
internal fun size(bytes: Long): String = when {
    bytes < 1_000_000 -> "${(bytes + 999) / 1000} kB"
    bytes < 1_000_000_000 -> "${(bytes + 500_000) / 1_000_000} MB"
    else -> ((bytes + 50_000_000) / 100_000_000).let { "${it / 10}.${it % 10} GB" }
}
