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
     *  matches. Does nothing while that path is being fetched, or when its folder is gone.
     *  [wifi]: not over mobile data or a phone's hotspot. */
    fun fetch(path: String, url: String, sha256: String, wifi: Boolean)
    /** Whether the connection now is one that a [fetch] with `wifi` waits out. */
    fun metered(): Boolean
    /** Bytes that can still be stored. */
    fun free(): Long
    /** Bytes fetched so far, or -1 when nothing is fetching that path. */
    fun arrived(path: String): Long
    fun cancel(folder: String)
    /** Calls back once it knows what an earlier run of the app left fetching. */
    fun whenReady(done: () -> Unit)
}

@Serializable internal data class KeptFile(val name: String, val sha256: String, val bytes: Long, val startMs: Long,
    val id: String = "", val length: Long? = null)

/** One version of a title: its files, and the server's [answers] its page needs. [pictures]: how many
 *  subtitle tracks were left out, because they are pictures. */
@Serializable internal data class Copy(val version: String, val files: List<KeptFile>, val answers: List<String> = emptyList(), val pictures: Int = 0) {
    val bytes get() = files.distinctBy { it.sha256 }.sumOf { it.bytes }
}

/** [copy] can be played. [coming] is being fetched, and replaces it once it is whole. [episode]: a podcast's.
 *  [video]: a film, or an episode of a show, which waits for Wi-Fi unless [anyNetwork].
 *  [album]: of music. Each of its files is a song, named by the song's id.
 *  [file]: one of the edition that was chosen (D158), called [edition]. */
@Serializable internal data class Kept(val id: String, val episode: Boolean, val title: String, val by: String,
    val copy: Copy? = null, val coming: Copy? = null, val wanted: Boolean = true, val video: Boolean = false, val anyNetwork: Boolean = false, val album: Boolean = false,
    val file: String? = null, val edition: String? = null)

/** Whose downloads these are: one profile's on one server. [address] names the saved sign-in. */
@Serializable internal data class Owner(val server: String, val viewer: String, val name: String, val hasPin: Boolean, val address: String) {
    val folder get() = "$server-$viewer"
}

@Serializable private data class Shelf(val owner: Owner, val kept: List<Kept> = emptyList())

/** The last known place in a title, and when. [episode]: a podcast's. [sent]: the server has it. [file]: the film's file it is in. */
@Serializable internal data class Place(val id: String, val episode: Boolean, val position: Long, val finished: Boolean, val at: Long, val sent: Boolean, val file: String? = null)

/** A listen the server didn't hear about (API-AUDIO §7.4). */
@Serializable internal data class Listen(val id: String, val item: String, val episode: Boolean, val started: Long, val ended: Long,
    val from: Long, val to: Long, val length: Long, val listened: Long)

@Serializable private data class Heard(val places: List<Place> = emptyList(), val listens: List<Listen> = emptyList())

private val wire = Json { ignoreUnknownKeys = true }

/** What was stored as [this], or null when it is damaged. */
private inline fun <reified T> String.stored() = try { wire.decodeFromString<T>(this) } catch (_: IllegalArgumentException) { null }

/** Everyone with downloads on this device, for listening without the server. */
internal fun KeptFiles.owners() = folders().mapNotNull { folder ->
    read("$folder/$SHELF")?.stored<Shelf>()?.takeIf { shelf -> shelf.kept.any { it.copy != null } }?.owner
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
 *  [client] is the server's name for this kind of device, which decides the formats; [plays] reports the
 *  video files it plays, as playback-info takes it. */
class Keep internal constructor(private var api: Phone, private val files: KeptFiles, owner: Owner, private var origin: String,
                                private val scope: CoroutineScope, private val client: String = "ios", private val plays: suspend () -> String = { "{}" }, private val now: () -> Long = ::wallClock) {
    internal var owner = owner
        private set
    private val folder = owner.folder
    private val jobs = SupervisorJob(scope.coroutineContext[Job])
    internal var kept by mutableStateOf(emptyList<Kept>())
        private set
    /** The list of downloads could not be read, so they were removed: nothing else says what the files are. */
    internal var damaged = false
        private set
    private var heard = files.read("$folder/$HEARD")?.stored<Heard>() ?: Heard()
    private val got = mutableStateMapOf<String, Long>()
    private val notes = mutableStateMapOf<String, String>()
    private val changed = mutableStateListOf<String>()
    private val working = mutableMapOf<String, Job>()
    private val sending = Mutex()
    /** The item whose answers are being collected, which a kept answer must not stand in for. */
    private var collecting: String? = null

    init {
        files.read("$folder/$SHELF")?.let { list ->
            val shelf = list.stored<Shelf>()
            if (shelf != null) kept = shelf.kept else {
                damaged = true
                files.cancel(folder); files.write(folder, null)
                files.write("$folder/$HEARD", wire.encodeToString(heard))
            }
        }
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

    /** A file of the edition that is kept, or is coming. */
    internal fun edition(id: String) = find(id)?.let { it.file ?: it.copy?.files?.singleOrNull()?.id }

    internal fun download(id: String, episode: Boolean, title: String, by: String, video: Boolean = false, album: Boolean = false, edition: Edition? = null) {
        if (working[id]?.isActive == true) return
        notes.remove(id)
        val before = find(id)
        kept = if (before == null) kept + Kept(id, episode, title, by, video = video, album = album, file = edition?.fileId, edition = edition?.title) else kept.map { if (it.id == id) it.copy(wanted = true) else it }
        save()
        work(id)
    }

    /** The episodes the last [downloadNext] of a show chose, in order. */
    internal val chosen = mutableStateMapOf<String, List<Video>>()

    /** Keeps the next few episodes of [series] that this profile has yet to watch (D145). */
    internal fun downloadNext(series: Video) {
        if (working[series.id]?.isActive == true) return
        notes.remove(series.id)
        working[series.id] = scope.launch(jobs) {
            try {
                // What was watched without the server decides which come next.
                push()
                val next = api.nextEpisodes(series.id)
                if (next.isEmpty()) notes[series.id] = "No unwatched episodes left to download."
                next.filter { find(it.id)?.copy == null }.forEach { download(it.id, false, it.keptTitle, it.copy(seriesTitle = series.title).keptBy, video = true) }
                chosen[series.id] = next
            } catch (e: CancellationException) { throw e }
            catch (e: Exception) { notes[series.id] = (e as? TransportError)?.message ?: "Could not find the next episodes. Try again." }
        }
    }

    internal fun waitsForWifi(id: String) = notes[id] == WIFI

    /** Lets a film use the connection there is. */
    internal fun anyway(id: String) {
        working.remove(id)?.cancel(); notes.remove(id)
        files.cancel("$folder/$id")
        change(id) { it.copy(anyNetwork = true) }
        work(id)
    }

    /** Why a title that isn't here could not be kept. */
    internal fun note(id: String) = notes[id]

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
    internal fun line(item: Kept) = listOfNotNull(item.edition, state(item)).joinToString(" · ")

    private fun state(item: Kept): String {
        val note = notes[item.id]
        val copy = item.copy
        return when {
            item.wanted && note == WIFI -> "$WIFI · ${size(item.coming?.bytes ?: 0)}"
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

    /** Whether the server could not give one of its caption tracks. */
    internal fun lacksCaptions(item: Kept) = item.copy?.let { copy -> copy.answers.any { it.startsWith(CAPTION) && !files.has(answer(item, copy, it)) } } == true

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

    /** Where [song] is in the download folder, or null when its album isn't downloaded. */
    internal fun song(song: Song): String? {
        val item = find(song.albumId)?.takeIf { it.album } ?: return null
        return item.copy?.files?.find { it.id == song.id }?.let { path(item, it) }
    }

    /** A kept film or episode for the player, from its last known place, or null when it isn't here.
     *  Addresses are paths in the download folder. The next episode follows only when it is here too.
     *  [file]: only if this is the edition that is here (D158). */
    internal fun plan(id: String, file: String? = null): Plan? {
        val item = find(id)?.takeIf { it.video && (file == null || file == edition(id)) } ?: return null
        val copy = item.copy ?: return null
        val held = copy.files.single()
        val about = try { wire.decodeFromString<OfflineVideo>(files.read(answer(item, copy, PLAYER)) ?: return null) } catch (_: Exception) { return null }
        return Plan(itemId = id, fileId = held.id, streamUrl = path(item, held), streamKind = "file",
            resumePositionMs = heard.places.find { it.id == id }?.let { resume(it, held.length) } ?: 0, durationMs = held.length,
            subtitles = about.subtitles.orEmpty().mapNotNull { track -> answer(item, copy, caption(track)).takeIf(files::has)?.let { track.copy(url = it) } },
            defaultSubtitleId = about.defaultSubtitleId, audioStreamIndex = about.audioStreamIndex, audioStreams = about.audioStreams, segments = about.segments,
            segmentSkip = about.segmentSkip, nextEpisode = about.nextEpisode?.takeIf { find(it.id)?.copy != null }, autoplayNext = about.autoplayNext)
    }

    /** Sends one request, or answers it from what is kept. A null [send]: the app is offline on purpose.
     *  With a kept answer at hand, a slow server isn't waited for, and one in trouble isn't needed. */
    suspend fun answer(method: String, path: String, send: (suspend () -> String)?): String {
        val item = if (method == "GET") kept.find { it.id != collecting && it.copy?.let { copy -> at(copy, path) >= 0 } == true } else null
        val asked = now()
        val ask: (suspend () -> String)? = send?.let { suspend {
            // What was heard here goes first, so that the title's page says the newer place.
            if (method == "GET" && heard.places.any { !it.sent && path.substringBefore('?').endsWith("/" + it.id) }) try { push() }
                catch (e: CancellationException) { throw e } catch (_: Exception) { /* Its own request says what is wrong. */ }
            it()
        } }
        if (item == null) {
            val fresh = (ask ?: throw Unreachable())()
            placed(method, path, fresh, asked)
            return fresh
        }
        val fresh = if (ask == null) null else try { withTimeoutOrNull(5000) { ask() } }
            catch (e: CancellationException) { throw e } catch (e: Exception) { if (e.isRefusal) throw e; null }
        val copy = find(item.id)?.copy
        if (fresh == null) {
            val text = copy?.let { files.read(answer(item, it, path)) } ?: throw Unreachable()
            val place = heard.places.find { it.id == item.id }
            if (path != detail(item) || place == null) return text
            if (item.video) {
                val about = Json.parseToJsonElement(text).jsonObject
                val state = about["user_state"] as? JsonObject ?: buildJsonObject { put("is_favorite", false) }
                return JsonObject(about + ("user_state" to JsonObject(state + mapOf("position_ms" to JsonPrimitive(resume(place, copy.files.single().length)), "played" to JsonPrimitive(place.finished))))).toString()
            }
            return JsonObject(Json.parseToJsonElement(text).jsonObject + ("progress" to buildJsonObject {
                put("position_ms", place.position); put("finished", place.finished)
            })).toString()
        }
        if (path == detail(item)) {
            if (heard.places.none { it.id == item.id && !it.sent }) progress(item, Json.parseToJsonElement(fresh).jsonObject)?.let { reached(item.id, item.episode, it) }
        } else if (copy != null && path in copy.answers && fresh != files.read(answer(item, copy, path))) files.write(answer(item, copy, path), fresh)
        return fresh
    }

    /** What is kept of an answer, without asking the server. */
    internal fun saved(path: String) = kept.firstNotNullOfOrNull { item -> item.copy?.takeIf { at(it, path) >= 0 }?.let { files.read(answer(item, it, path)) } }

    /** Notes where the server says a book is now, after a write that began at [asked]. */
    private fun placed(method: String, path: String, answer: String, asked: Long) {
        val parts = path.split('/')
        if (method != "PUT" && method != "DELETE" || parts.size != 3 || parts[2] != "progress") return
        // The listener may have moved on while it was sent.
        if (heard.places.any { it.id == parts[1] && it.at > asked }) return
        val episode = parts[0] == "podcast-episodes"
        if (method == "PUT") reached(parts[1], episode, Json.parseToJsonElement(answer))
        else put(Place(parts[1], episode, 0, false, now(), true))
    }

    /** The place in a title's detail. A film's is part of its state for the profile. */
    private fun progress(item: Kept, about: JsonObject): JsonElement? = if (!item.video) about["progress"]
        else (about["user_state"] as? JsonObject)?.let { state -> buildJsonObject {
            // The place is in the edition last played, and may not be the one kept.
            val other = item.file != null && (about["editions"] as? JsonArray).orEmpty().map { it.jsonObject }
                .any { it["selected"]?.jsonPrimitive?.booleanOrNull == true && it["file_id"]?.jsonPrimitive?.content != item.file }
            put("position_ms", if (other) 0 else state["position_ms"]?.jsonPrimitive?.longOrNull ?: 0)
            put("finished", state["played"] ?: JsonPrimitive(false))
        } }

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
    internal fun at(id: String, episode: Boolean, position: Long, finished: Boolean, file: String? = null) = put(Place(id, episode, position, finished, now(), false, file))

    /** The same for a film or an episode of a show. As on the server, 90% counts as watched, and watched stays watched. */
    internal fun at(plan: Plan, position: Long) = at(plan.itemId, false, position,
        over(position, plan.durationMs) || heard.places.find { it.id == plan.itemId }?.finished == true, plan.fileId.ifEmpty { null })

    private fun over(position: Long, length: Long?) = length != null && length > 0 && position * 100 >= length * 90

    /** Where a film goes on: after it was watched to its end, at the start (D183). */
    private fun resume(place: Place, length: Long?) = if (place.finished && over(place.position, length)) 0 else place.position

    /** Whether the place in [id] has waited to be sent. Another device may have moved on by now, so it goes
     *  with [push], which says when it was reached. */
    internal fun waited(id: String) = heard.places.any { it.id == id && !it.sent && now() - it.at > 15_000 }

    /** The server took [position] as it was reached. */
    internal fun told(id: String, position: Long) { heard.places.find { it.id == id && it.position == position }?.let { put(it.copy(sent = true)) } }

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
            // Asking for a film's manifest can start a copy, so only its page is asked for.
            if (item.video) { api.text(detail(item)); return@forEach }
            val manifest = api.manifest(item.id, item.episode, item.album)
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
            val manifest = try { if (item.video) api.videoManifest(id, plays(), item.file) else api.manifest(id, item.episode, item.album) }
                catch (_: Unreachable) { notes[id] = "Waiting for the server"; delay(15_000); continue }
            if (!manifest.downloadable) {
                if (manifest.reason == "not_downloaded" && !asked) {
                    try { api.fetch(id) } catch (_: Unreachable) { notes[id] = "Waiting for the server"; delay(15_000); continue }
                    asked = true
                    continue
                }
                val note = when (manifest.reason) {
                    "converting" -> if (item.video) "The server is preparing this. You can close Parlour and open it again later." else "The server is converting this for this device"
                    "downloading" -> "The server is getting this episode first"
                    else -> null
                }
                if (manifest.reason == "needs_conversion") {
                    stop(id, "This server can't convert this video for a phone.")
                    // Nothing to try again, so it leaves the list. Its page says why.
                    if (item.copy == null) { kept = kept.filter { it.id != id }; save() }
                    return
                }
                if (note == null) { stop(id, when (manifest.reason) {
                    "not_downloaded" -> "The server could not get this episode from its publisher. Try again later."
                    "conversion_failed" -> "The server could not convert this for this device."
                    "in_parts" -> "This film is in several files, so it can't be kept on a device."
                    "no_room" -> "The server has no room to prepare this."
                    "changing" -> "Its files are changing on the server. Try again after the next scan."
                    else -> "Its files are not available right now."
                }); return }
                notes[id] = note
                delay(5000); continue
            }
            notes.remove(id)
            val coming = Copy(requireNotNull(manifest.version), manifest.files.map { KeptFile(it.name, it.sha256, it.sizeBytes, it.startMs, it.itemId ?: it.fileId.orEmpty(), it.durationMs) },
                pictures = manifest.video?.pictureSubtitlesLeftOut ?: 0)
            if (item.coming?.version != coming.version) {
                drop(item, item.coming, item.copy)
                val answers = try { collect(item, coming, manifest.video) } catch (_: Unreachable) { notes[id] = "Waiting for the server"; delay(15_000); continue }
                change(id) { it.copy(coming = coming.copy(answers = answers)) }
            }
            val need = left(item, coming)
            // Those before it in the list get the space first.
            val taken = kept.takeWhile { it.id != id }.filter { it.wanted }.sumOf { left(it, it.coming) }
            val free = (files.free() - taken).coerceAtLeast(0)
            if (need > 0 && need + SPARE > free) {
                stop(id, "Not enough space: this needs ${size(need)} and ${size(free)} is free${if (taken > 0) " beside the other downloads" else ""}."); return
            }
            val wifi = item.video && !item.anyNetwork
            manifest.files.zip(coming.files).forEach { (from, file) ->
                val path = path(item, file)
                if (!files.has(path)) files.fetch(path, origin + from.url, file.sha256, wifi)
            }
            while (true) {
                if (wifi && files.metered()) notes[id] = WIFI else if (notes[id] == WIFI) notes.remove(id)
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

    /** The bytes of [copy] that have yet to arrive. */
    private fun left(item: Kept, copy: Copy?) = copy?.files.orEmpty().distinctBy { it.sha256 }.sumOf { file ->
        val path = path(item, file)
        if (files.has(path)) 0 else file.bytes - files.arrived(path).coerceAtLeast(0)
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
    private suspend fun collect(item: Kept, copy: Copy, video: OfflineVideo?): List<String> {
        collecting = item.id
        try {
            val first = detail(item)
            val text = api.text(first)
            val about = Json.parseToJsonElement(text).jsonObject
            val captions = video?.subtitles.orEmpty().filter { it.url?.startsWith("/api/v1/") == true }
            val paths = if (item.video) wire.decodeFromString<Video>(text).let { listOfNotNull(it.posterId?.let(::posterPath), it.widePicture) }
                else if (item.episode) listOfNotNull(about["artwork_url"]?.jsonPrimitive?.contentOrNull?.removePrefix("/api/v1/"), "podcast-episodes/${item.id}/chapters")
                else listOfNotNull(posterPath(item.id, large = true).takeIf { about["has_cover"]?.jsonPrimitive?.booleanOrNull == true }, "audiobooks/${item.id}/bookmarks".takeIf { !item.album }) +
                    if (item.album) copy.files.map { lyricsPath(it.id) } else emptyList()
            val all = copy.copy(answers = listOf(first) + paths + if (video == null) emptyList() else listOf(PLAYER) + captions.map(::caption))
            // The captions' addresses run out, and hold a key.
            val player = video?.let { of -> wire.encodeToString(of.copy(subtitles = captions.map { it.copy(url = null) })) }
            if (!files.write(answer(item, all, first), text) || player != null && !files.write(answer(item, all, PLAYER), player)) throw TransportError("Could not save to this device. Check its free space.")
            progress(item, about)?.let { if (heard.places.none { it.id == item.id }) reached(item.id, item.episode, it) }
            (paths.map { it to it } + captions.map { caption(it) to it.url!!.removePrefix("/api/v1/") }).forEach { (name, path) ->
                // Without an answer all of it is asked for again. What the server refuses is left out.
                try { files.write(answer(item, all, name), api.text(path)) } catch (e: Exception) { if (e is CancellationException || e is Unreachable) throw e }
            }
            return all.answers
        } finally { collecting = null }
    }

    private fun detail(item: Kept) = if (item.album) api.albumPath(item.id) else if (item.video) "items/${item.id}" else (if (item.episode) "podcast-episodes/" else "audiobooks/") + item.id + "?client=$client"

    /** Named by its content, so a changed book fetches only the files that changed. */
    private fun path(item: Kept, file: KeptFile) = "$folder/${item.id}/${file.sha256}.${file.name.substringAfterLast('.', "bin").lowercase()}"

    private fun answer(item: Kept, copy: Copy, path: String) = "$folder/${item.id}/${copy.version.take(16)}-${at(copy, path)}"

    /** Which of [copy]'s answers is [path]'s, or -1. A picture is kept at one size, which answers for all of them. */
    private fun at(copy: Copy, path: String) = copy.answers.indexOf(path).takeIf { it >= 0 || "/artwork" !in path }
        ?: copy.answers.indexOfFirst { it.substringBefore('?') == path.substringBefore('?') }

    /** Removes what [old] has and [stays] doesn't. */
    private fun drop(item: Kept, old: Copy?, stays: Copy?) {
        fun all(copy: Copy?) = copy?.let { of -> of.files.map { path(item, it) } + of.answers.map { answer(item, of, it) } }.orEmpty()
        (all(old) - all(stays).toSet()).forEach { files.write(it, null) }
    }

    private fun change(id: String, how: (Kept) -> Kept) { kept = kept.map { if (it.id == id) how(it) else it }; save() }

    private fun save() { files.write("$folder/$SHELF", wire.encodeToString(Shelf(owner, kept))) }
}

/** What the Downloads list calls a film or an episode of a show. */
internal val Video.keptTitle get() = named
/** "Harbour · Season 1", under an episode. */
internal val Video.keptBy get() = listOfNotNull(seriesTitle, seasonNumber?.let { "Season $it" }).joinToString(" · ")
/** An episode kept before its page named the show (D168) takes the name from the list. */
internal fun Video.keptAs(item: Kept) = if (seriesTitle != null || item.by.isEmpty()) this else copy(seriesTitle = item.by.substringBefore(" · Season "))

private const val SHELF = "kept.json"
private const val HEARD = "heard.json"
private const val WIFI = "Waiting for Wi-Fi"

/** What a film's player needs, kept beside the server's answers and named like one. */
private const val PLAYER = "player"
private const val CAPTION = "caption/"
private fun caption(track: Caption) = CAPTION + track.id

/** Left free on the device. */
const val SPARE = 200_000_000L

/** "840 kB", "312 MB" or "1.2 GB" */
internal fun size(bytes: Long): String = when {
    bytes < 1_000_000 -> "${(bytes + 999) / 1000} kB"
    bytes < 1_000_000_000 -> "${(bytes + 500_000) / 1_000_000} MB"
    else -> ((bytes + 50_000_000) / 100_000_000).let { "${it / 10}.${it % 10} GB" }
}
