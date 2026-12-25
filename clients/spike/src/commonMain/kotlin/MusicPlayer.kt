import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import parlour.api.ArtistRef
import parlour.api.Song
import kotlin.math.pow
import kotlin.random.Random

/** A song in the queue. The same song can be in it twice, so each place has
 *  its own key. [at]: when the server gave its address. */
class Queued(val key: Int, val song: Song, val at: Long)

enum class Repeat { Off, All, One }

/** What plays, what comes after, and the order before a shuffle. The rules
 *  are the web player's (`web/src/lib/music.ts`). */
data class SongQueue(val songs: List<Queued> = emptyList(), val index: Int = 0, val unshuffled: List<Queued>? = null) {
    val current get() = songs.getOrNull(index)

    /** Shuffles what is still to come, or puts the queue back in its order. */
    fun shuffled(on: Boolean, random: Random): SongQueue = when {
        on == (unshuffled != null) -> this
        on -> copy(songs = songs.take(index + 1) + songs.drop(index + 1).shuffled(random), unshuffled = songs)
        else -> SongQueue(unshuffled!!, unshuffled.indexOfFirst { it.key == current?.key }.coerceAtLeast(0))
    }

    fun plus(more: List<Queued>, next: Boolean): SongQueue {
        fun into(list: List<Queued>) = if (!next) list + more
            else (list.indexOfFirst { it.key == current?.key } + 1).let { list.take(it) + more + list.drop(it) }
        return copy(songs = into(songs), unshuffled = unshuffled?.let(::into))
    }

    /** The song playing can't be taken out. */
    fun minus(key: Int): SongQueue {
        val place = songs.indexOfFirst { it.key == key }
        if (place < 0 || place == index) return this
        return SongQueue(songs.filter { it.key != key }, if (place < index) index - 1 else index, unshuffled?.filter { it.key != key })
    }

    /** How far to turn the current song down, in dB (D152). A song next to another of its album
     *  takes the album's gain, so the album keeps its own balance. */
    val gain: Double get() {
        val song = current?.song ?: return 0.0
        fun beside(at: Int) = songs.getOrNull(at)?.song?.albumId == song.albumId
        val along = unshuffled == null && (beside(index - 1) || beside(index + 1))
        return (if (along) song.albumGainDb else null) ?: song.gainDb ?: 0.0
    }

    /** Where to go when a song [ended], or on Next; null at the end. Repeating
     *  one song is about its end: Next still moves on. */
    fun after(repeat: Repeat, ended: Boolean): Int? = when {
        songs.isEmpty() -> null
        repeat == Repeat.One && ended -> index
        index + 1 < songs.size -> index + 1
        repeat == Repeat.Off -> null
        else -> 0
    }
}

/** Plays songs one after another, also while the phone is locked. [local]: where a song is in the
 *  download folder, when its album is kept on this device (D149). [even]: songs are turned down to
 *  sound equally loud (D152). */
class MusicPlayer(private val api: Phone, private val origin: String, private val speaker: Speaker, private val scope: CoroutineScope,
                  private val random: Random = Random.Default, private val clock: () -> Long = monotonic(), private val local: (Song) -> String? = { null },
                  even: Boolean = true) : SpeakerEvents {
    var queue by mutableStateOf(SongQueue())
        private set
    var repeat by mutableStateOf(Repeat.Off)
        private set
    var playing by mutableStateOf(false)
        private set
    var even by mutableStateOf(even)
        private set
    /** Waiting for the server to make this song's AAC copy. */
    var preparing by mutableStateOf(false)
        private set
    var position by mutableStateOf(0L)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    /** One song's reports. It has a session once the server answered. */
    private class Heard(val song: Song) { var session: String? = null }

    private var keys = 0
    private var wanted by mutableStateOf(false)
    private var loaded = false
    /** The song's gain in dB, settled when it starts. */
    private var gain = 0.0
    /** The song that is loaded plays from this device. */
    private var here = false
    private var retried = false
    private var heard: Heard? = null
    private var pictured: String? = null
    private var opening: Job? = null
    private var coming: Job? = null
    /** The place in the queue that the speaker goes on to by itself. */
    private var lined: Int? = null
    private var ticking: Job? = null
    private var lastReport = 0L
    private val order = Mutex()

    val song get() = queue.current?.song
    val length get() = speaker.length().takeIf { it > 0 && loaded } ?: song?.durationMs ?: 0
    val shuffled get() = queue.unshuffled != null

    /** Whether it is playing a file of the download of [album]. */
    fun playsFrom(album: String) = here && song?.albumId == album

    /** What the button shows: a song that is still loading is on its way. */
    val on get() = playing || wanted

    init { speaker.listen(this, 0) }

    private fun queued(songs: List<Song>) = songs.map { Queued(++keys, it, clock()) }

    /** Plays [songs] from [index]. Shuffled without one, any may come first. */
    fun play(songs: List<Song>, index: Int? = 0, shuffle: Boolean = false) {
        if (songs.isEmpty()) return
        val all = queued(songs)
        queue = if (!shuffle) SongQueue(all, index ?: 0) else {
            val first = index?.let { all[it] } ?: all.random(random)
            SongQueue(listOf(first) + (all - first).shuffled(random), 0, all)
        }
        go(queue.index)
    }

    fun add(songs: List<Song>, next: Boolean) {
        if (queue.current == null) play(songs) else { queue = queue.plus(queued(songs), next); lineUp() }
    }

    fun remove(key: Int) { queue = queue.minus(key); lineUp() }
    fun jump(key: Int) { queue.songs.indexOfFirst { it.key == key }.takeIf { it >= 0 }?.let(::go) }
    fun next() { queue.after(repeat, ended = false)?.let(::go) }

    /** The song's start, or the song before when this one has only just begun. */
    fun previous() { if (position > 3000 || queue.index == 0) seek(0) else go(queue.index - 1) }

    fun shuffle() { queue = queue.shuffled(!shuffled, random); lineUp() }
    fun repeatNext() { repeat = Repeat.entries[(repeat.ordinal + 1) % Repeat.entries.size]; lineUp() }

    fun evenOut(on: Boolean) { even = on; level() }
    private fun level() = speaker.volume(if (even) 10.0.pow(gain / 20) else 1.0)

    fun toggle() = if (on) pause() else resume()

    private fun resume() {
        if (loaded) { wanted = true; speaker.play(1.0) } else { retried = false; open(position) }
    }

    fun pause() { wanted = false; speaker.pause() }

    fun seek(to: Long) {
        position = to.coerceIn(0, length.coerceAtLeast(0))
        if (loaded) speaker.seek(position)
        show()
    }

    fun close() {
        finish()
        opening?.cancel(); coming?.cancel(); ticking?.cancel()
        wanted = false; playing = false
        speaker.listen(null, 0)
        speaker.close()
    }

    private fun go(index: Int) {
        finish()
        queue = queue.copy(index = index)
        retried = false
        open(0)
    }

    private fun Queued.isFresh() = song.plan != null && clock() - at < FRESH_FOR

    /** A song whose address is ready starts at once: with the phone locked, iOS
     *  suspends an app that is silent for long. */
    private fun open(at: Long) {
        val entry = queue.current ?: return
        opening?.cancel(); coming?.cancel()
        lined = null
        position = at; error = null; wanted = true; loaded = false; preparing = false; here = false
        if (local(entry.song) != null || entry.isFresh() && !entry.song.isCopy) { load(entry.song); return }
        speaker.pause()
        wanted = true
        opening = scope.launch {
            try {
                val song = fresh(entry)
                if (song.isCopy) while (!api.ready(song.streamUrl)) { preparing = true; delay(2000) }
                preparing = false
                load(song)
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { preparing = false; lost() }
        }
    }

    private fun load(song: Song) {
        loaded = true
        gain = queue.gain; level()
        speaker.load(address(song), position, wanted, 1.0)
        present(song)
    }

    private fun address(song: Song) = local(song) ?: (origin + song.streamUrl)

    /** Shows [song], which the speaker has, and lines up the one after it. */
    private fun present(song: Song) {
        here = local(song) != null
        if (pictured != song.albumId) speaker.cover(null)
        show()
        if (pictured != song.albumId) { pictured = song.albumId; if (song.hasCover) scope.launch {
            try { api.poster(song.albumId, large = true).let { if (this@MusicPlayer.song?.albumId == song.albumId) speaker.cover(it) } }
            catch (e: CancellationException) { throw e } catch (_: Exception) { pictured = null }
        } }
        lineUp()
    }

    private suspend fun fresh(entry: Queued): Song {
        if (entry.isFresh()) return entry.song
        val now = Queued(entry.key, api.song(entry.song.id), clock())
        fun List<Queued>.swapped() = map { if (it.key == now.key) now else it }
        queue = queue.copy(songs = queue.songs.swapped(), unshuffled = queue.unshuffled?.swapped())
        return now.song
    }

    /** Gives the speaker the song that follows this one, once its address and copy are ready.
     *  After a failure the songs are loaded one by one: it may have been the next one that failed. */
    private fun lineUp() {
        coming?.cancel()
        val entry = if (loaded) queue.after(repeat, ended = true)?.let { queue.songs[it] } else null
        if (lined != null) {
            if (lined == entry?.key || !speaker.next(null)) return
            lined = null
        }
        if (entry == null) return
        coming = scope.launch {
            try {
                val song = if (local(entry.song) != null) entry.song else fresh(entry)
                if (local(song) == null && song.isCopy) while (!api.ready(song.streamUrl)) delay(5000)
                if (!retried && speaker.next(address(song))) lined = entry.key
            } catch (e: CancellationException) { throw e } catch (_: Exception) { /* Asked for again when it is due. */ }
        }
    }

    private fun lost() {
        wanted = false; loaded = false
        error = if (here) "Could not play the copy of “${song?.title}” on this device. Try again, or remove the download."
            else "Could not play “${song?.title}”. Check the connection and try again."
        show()
    }

    override fun playing(now: Boolean) {
        if (now) begin()
        if (now == playing) return
        playing = now
        if (now) wanted = true else if (loaded && opening?.isActive != true) wanted = false
        show()
        ticking?.cancel()
        if (now) {
            lastReport = clock()
            ticking = scope.launch { while (true) { delay(500); tick() } }
        } else if (heard != null) tell()
    }

    /** The next song can follow without a pause between, so [playing] alone
     *  doesn't tell that it started. */
    private fun begin() { if (heard == null && loaded) song?.let { heard = Heard(it); tell() } }

    private fun tick() {
        if (!loaded) return
        begin()
        position = speaker.place()
        if (clock() - lastReport >= REPORT_EVERY) tell()
    }

    override fun ended() {
        position = length
        finish()
        val next = queue.after(repeat, ended = true)
        if (next != null) { go(next); return }
        // Play starts the last song again.
        ticking?.cancel()
        playing = false; wanted = false; loaded = false; position = 0
        speaker.pause()
        show()
    }

    override fun moved() {
        val key = lined ?: return
        lined = null
        // The speaker's length is the new song's by now.
        loaded = false
        if (length > 0) position = length
        finish()
        val index = queue.songs.indexOfFirst { it.key == key }
        // Taken out of the queue at the last moment.
        if (index < 0) { queue.after(repeat, ended = true)?.let(::go) ?: pause(); return }
        queue = queue.copy(index = index)
        gain = queue.gain; level()
        retried = false; loaded = true; position = 0
        present(queue.songs[index].song)
        if (playing) begin()
    }

    /** Addresses last 6 hours, so one failure asks for a new one and goes on. */
    override fun failed() {
        val again = on
        loaded = false; playing = false
        ticking?.cancel()
        if (retried || !again) { lost(); return }
        retried = true
        val entry = queue.current ?: return
        val stale = Queued(entry.key, entry.song.copy(plan = null), entry.at)
        queue = queue.copy(songs = queue.songs.map { if (it.key == stale.key) stale else it })
        open(position)
    }

    override fun remotePlay() { if (!on) resume() }
    override fun remotePause() = pause()
    override fun remoteSkip(seconds: Int) = seek(position + seconds * 1000L)
    override fun remoteSeek(position: Long) = seek(position)
    override fun remoteNext() = next()
    override fun remotePrevious() = previous()

    private fun show() { song?.let { speaker.song(it.title, it.artists.names, it.album, position, length, playing) } }

    private fun finish() { if (heard != null) tell(stopped = true) }

    /** Reports the song playing, one at a time and in order. */
    private fun tell(stopped: Boolean = false) {
        val heard = heard ?: return
        lastReport = clock()
        val at = position
        val length = length
        if (stopped) this.heard = null
        scope.launch { order.withLock {
            try {
                // A song skipped at once may stop before the server answered its start.
                val session = heard.session
                if (session == null || !stopped) heard.session = api.heard(heard.song, at, length, session)
                if (stopped) api.heard(heard.song, at, length, heard.session, true)
            } catch (e: CancellationException) { throw e }
            catch (_: StoppedByAdmin) {
                if (this@MusicPlayer.heard !== heard) return@withLock
                this@MusicPlayer.heard = null
                pause()
                loaded = false
                error = "An administrator stopped the music."
            } catch (_: Exception) { /* Only a count is lost. */ }
        } }
    }
}

private const val REPORT_EVERY = 15_000L
private const val FRESH_FOR = 5 * 3600_000L

internal val Song.isCopy get() = plan != null && plan.action != "DirectPlay"

internal val List<ArtistRef>.names get() = joinToString(", ") { it.name }
