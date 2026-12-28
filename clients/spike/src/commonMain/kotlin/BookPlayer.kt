import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import parlour.api.Book
import parlour.api.BookProgress
import parlour.api.Chapter
import parlour.api.Episode
import kotlin.time.TimeSource
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

/** The phone's audio output: one file at a time. Positions are in that
 *  file, in ms. The native side implements it. */
interface Speaker {
    /** [back]: how far the lock screen's back button skips, in seconds. 0: it
     *  has next and previous buttons instead, for music. */
    fun listen(events: SpeakerEvents?, back: Int)
    fun load(url: String, position: Long, play: Boolean, speed: Double)
    /** What follows the loaded song without a gap, in place of what was to follow. False: too
     *  late, because the one before has begun, and [SpeakerEvents.moved] is on its way. */
    fun next(url: String?): Boolean
    /** Plays at this [share] of the device's volume, from 0 to 1, until the next [listen]. */
    fun volume(share: Double)
    fun play(speed: Double)
    fun pause()
    fun seek(position: Long)
    fun place(): Long
    /** The loaded file's own length, or 0 until it is known. */
    fun length(): Long
    /** What the lock screen shows. [elapsed] and [length] are the chapter's. */
    fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean)
    /** The lock screen's picture, as base64. Null takes the last one away. */
    fun cover(data: String?)
    /** Plays a radio station's live stream from its newest part. Pausing drops it. */
    fun live(url: String)
    /** What the lock screen shows of a station. */
    fun station(name: String, title: String?, playing: Boolean)
    /** What the lock screen shows of a song. */
    fun song(title: String, artist: String, album: String, elapsed: Long, length: Long, playing: Boolean)
    /** Stops, and gives back the lock screen. */
    fun close()
}

/** What the audio output and the lock screen tell the player. */
interface SpeakerEvents {
    /** Playing started or paused, whoever asked. */
    fun playing(now: Boolean)
    fun ended()
    /** The song given to [Speaker.next] has begun. */
    fun moved() {}
    fun failed()
    fun remotePlay()
    fun remotePause()
    fun remoteSkip(seconds: Int)
    /** The lock screen's scrubber, from the start of the chapter. */
    fun remoteSeek(position: Long)
    fun remoteNext() {}
    fun remotePrevious() {}
}

/** Plays one book, file after file, and keeps its place on the server. A
 *  podcast [episode] plays as a book of one file.
 *  Every position is from the start of the book, as the server stores it.
 *  The rules are the web player's (`routes/book/[id]`): the place is saved
 *  every 15 s and on pause, and listening is a session that counts only the
 *  time actually played. Speed and the sleep timer stay on the phone (D35). */
class BookPlayer(
    private val api: Phone, book: Book, private val origin: String, private val speaker: Speaker,
    private val scope: CoroutineScope, speed: Double = 1.0,
    val episode: Episode? = null, private val clock: () -> Long = monotonic(), private val keep: Keep? = null,
    /** An [episode] was played for this many ms more. */
    private val heard: ((Episode, Long) -> Unit)? = null,
) : SpeakerEvents {
    var book by mutableStateOf(book)
        private set
    var position by mutableStateOf(book.resumePosition)
        private set
    var playing by mutableStateOf(false)
        private set
    /** Waiting for the server to make this file's AAC copy. */
    var preparing by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    var speed by mutableStateOf(speed)
        private set
    /** Playing time left before the sleep timer pauses. */
    var sleepLeft by mutableStateOf<Long?>(null)
        private set
    var sleepAtChapterEnd by mutableStateOf(false)
        private set

    private var pictured = false
    private var track = -1
    private var wanted = false
    private var opening: Job? = null
    private var ticking: Job? = null
    /** The stream addresses have run out, or were revoked. */
    private var stale = false
    private var retried = false
    private var session: String? = null
    /** What is heard while the server is out of reach. It is sent later, with [keep]. */
    private var listen by mutableStateOf<Listen?>(null)
    private var stoppedByAdmin = false
    private var listened = 0L
    private var told = book.resumePosition
    /** The place that was last saved. A player that stands still, or is closed hours later,
     *  doesn't save it again: another device may have moved on since. */
    private var saved = book.resumePosition
    /** Counts the places to save, because only the newest has to be sent. */
    private var saves = 0
    private var lastTick = 0L
    private var lastSync = 0L
    private val order = Mutex()

    /** The place is kept on the phone, because the server can't be reached. */
    val away get() = listen != null
    /** It plays from the phone's own files. */
    val local get() = book.tracks?.firstOrNull()?.isLocal == true

    val chapter: Chapter? get() = book.chapterAt(position)
    private val chapterStart get() = chapter?.startMs ?: 0
    /** An episode's length can be unknown until its file is open. */
    private val end get() = book.durationMs.takeIf { it > 0 } ?: Long.MAX_VALUE
    private val chapterEnd get() = chapter?.endMs ?: end

    /** Seconds the back button skips: the web's 30 for books, 15 for episodes. */
    val back = if (episode == null) 30 else 15

    init { speaker.listen(this, back) }

    fun toggle() = if (playing || wanted) pause() else play()

    fun play() {
        error = null
        stoppedByAdmin = false
        open(if (position >= end) 0 else position, true)
    }

    fun pause() {
        wanted = false
        speaker.pause()
    }

    fun seek(to: Long) {
        open(to.coerceIn(0, end), playing || wanted)
        if (session != null || away) sync()
    }

    fun skip(seconds: Int) = seek(position + seconds * 1000L)

    fun playAt(value: Double) {
        speed = value
        if (playing) speaker.play(value)
        show()
    }

    fun sleepIn(minutes: Int?) {
        sleepAtChapterEnd = false
        sleepLeft = minutes?.let { it * 60_000L }
    }

    fun sleepAtEndOfChapter() {
        sleepLeft = null
        sleepAtChapterEnd = true
    }

    /** Stops for good: another book, or the listener closed the player. */
    fun close() {
        count()
        opening?.cancel(); ticking?.cancel()
        wanted = false; playing = false
        speaker.listen(null, back)
        speaker.close()
        if (session != null || away) sync(stopped = true)
    }

    private fun fileAt(at: Long) = book.tracks.orEmpty().indexOfLast { it.startMs <= at }.coerceAtLeast(0)

    private fun open(at: Long, play: Boolean) {
        val index = fileAt(at)
        position = at
        wanted = play
        // Still opening this file: it starts from the new place.
        if (index == track && opening?.isActive == true) return
        if (index == track && !stale) {
            // It may have stopped by itself, at the end or for another app's sound.
            if (!play) speaker.pause()
            speaker.seek(at - book.tracks!![index].startMs)
            if (play) speaker.play(speed)
            show()
            return
        }
        opening?.cancel()
        speaker.pause()
        track = index
        opening = scope.launch {
            try {
                // From this device when it is here. An update can have replaced its files meanwhile.
                val here = keep?.local(book, episode)
                if (here != null) book = here
                else if (stale || local) book = if (episode == null) api.book(book.id) else api.episode(book.id).asBook(book.chapters.orEmpty())
                stale = false
                track = fileAt(position)
                val file = book.tracks!![track]
                if (file.isCopy) while (!api.ready(file.streamUrl)) { preparing = true; delay(2000) }
                speaker.load(if (file.isLocal) file.streamUrl else origin + file.streamUrl, position - file.startMs, wanted, speed)
                show()
                // Have the next file's copy made before it is needed.
                book.tracks!!.getOrNull(track + 1)?.takeIf { it.isCopy }?.let { next -> scope.launch {
                    try { api.ready(next.streamUrl) } catch (e: CancellationException) { throw e } catch (_: Exception) {}
                } }
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { lost() }
            finally { preparing = false }
        }
    }

    private fun lost() {
        stale = true; wanted = false; track = -1
        error = if (local) "Could not play the copy on this device. Try again, or remove the download." else when (episode?.delivery) {
            null -> "Could not play this book. Check the connection and try again."
            "enclosure" -> "Could not play the publisher's copy of this episode. Their server may be down, or the file has moved."
            else -> "Could not play this episode. Check the connection and try again."
        }
    }

    override fun playing(now: Boolean) {
        if (now == playing) return
        if (!now) count()
        playing = now
        // Moving on to the next file pauses too, but the listener didn't.
        if (now) wanted = true else if (opening?.isActive != true) wanted = false
        lastTick = clock()
        show()
        if (now && !pictured && book.hasCover == true) { pictured = true; scope.launch {
            try { speaker.cover(if (episode == null) api.poster(book.id, large = true) else api.picture(episode.artworkUrl!!)) } catch (e: CancellationException) { throw e } catch (_: Exception) {}
        } }
        ticking?.cancel()
        if (now) {
            lastSync = clock()
            if (session == null) sync(save = false)
            ticking = scope.launch { while (true) { delay(500); tick() } }
        } else if (!stoppedByAdmin) sync()
    }

    private fun count() {
        val now = clock()
        if (playing) {
            listened += now - lastTick
            episode?.let { heard?.invoke(it, now - lastTick) }
        }
        lastTick = now
    }

    private fun tick() {
        val spent = clock() - lastTick
        count()
        // The output still holds the file before.
        if (opening?.isActive == true) return
        val file = book.tracks!!.getOrNull(track) ?: return
        if (episode != null) measure()
        val before = chapterStart
        val end = chapterEnd
        val now = file.startMs + speaker.place()
        if (now > position) retried = false
        position = now.coerceIn(0, this.end)
        if (chapterStart != before) show()
        val left = sleepLeft?.minus(spent)
        if (left != null) sleepLeft = left.takeIf { it > 0 }
        if (left != null && left <= 0 || sleepAtChapterEnd && position >= end) { sleepAtChapterEnd = false; pause() }
        else if (clock() - lastSync >= SYNC_EVERY) sync()
    }

    /** The publisher's file is often longer or shorter than the feed says.
     *  Small changes are an estimate settling. */
    private fun measure() {
        val length = speaker.length()
        if (length <= 0 || length - book.durationMs in -1000..1000) return
        book = book.copy(durationMs = length, chapters = book.chapters.orEmpty().endingAt(length))
        show()
    }

    override fun ended() {
        val next = book.tracks!!.getOrNull(track + 1)
        if (next != null) {
            val sleep = sleepAtChapterEnd && next.startMs >= chapterEnd - 1000
            if (sleep) sleepAtChapterEnd = false
            count()
            open(next.startMs, !sleep)
            return
        }
        count()
        ticking?.cancel()
        playing = false; wanted = false; sleepLeft = null; sleepAtChapterEnd = false
        // Or the end of a phone call would start it again.
        speaker.pause()
        if (episode != null) measure()
        if (book.durationMs > 0) position = book.durationMs
        show()
        sync(stopped = true, finished = true)
    }

    /** Addresses last 6 hours, so one failure asks for new ones and goes on. */
    override fun failed() {
        val again = playing || wanted
        count()
        ticking?.cancel()
        playing = false; stale = true; track = -1
        if (retried || !again) { lost(); show(); return }
        retried = true
        open(position, true)
    }

    override fun remotePlay() = play()
    override fun remotePause() = pause()
    override fun remoteSkip(seconds: Int) = skip(seconds)
    override fun remoteSeek(position: Long) = seek(chapterStart + position)

    private fun show() {
        val length = chapterEnd.takeIf { it < Long.MAX_VALUE }?.minus(chapterStart) ?: 0
        speaker.show(chapter?.title ?: book.title, book, position - chapterStart, length, speed, playing)
    }

    /** Saves the place and reports the session, one at a time and in order. */
    private fun sync(save: Boolean = true, stopped: Boolean = false, finished: Boolean = false) {
        lastSync = clock()
        val at = position
        val moved = save && (at != saved || finished)
        // On the phone first, so the place survives whatever happens next, with the time it was reached.
        val kept = keep != null && (!moved || keep.at(book.id, episode != null, at, finished))
        if (moved) saves++
        if (kept) saved = at
        val turn = saves
        scope.launch { order.withLock {
            // A newer one waits behind this. With a server that doesn't answer there would be more and more.
            if (moved && !stopped && turn != saves) return@withLock
            val spent = listened
            if (away) heardAway(at, spent)
            try {
                if (away) {
                    keep!!.push()
                    listen = null
                    // The place went along.
                    if (!playing) return@withLock
                }
                if (moved) {
                    val waited = keep?.takeIf { it.waited(book.id) }
                    waited?.push()
                    book = book.copy(progress = if (waited != null) BookProgress(at, finished) else api.progress(book.id, at, true.takeIf { finished }, episode = episode != null))
                    if (!kept) saved = at
                }
                if (!playing && session == null) return@withLock
                val reported = session != null
                session = api.listened(book, at, spent, session, stopped, episode != null)
                if (reported) listened -= spent
                told = at
                if (error == NOT_SAVED) error = null
            } catch (e: CancellationException) { throw e }
            catch (_: StoppedByAdmin) {
                // Its addresses are revoked too.
                session = null; listened = 0; stoppedByAdmin = true
                pause()
                stale = true; track = -1
                error = "An administrator stopped this listening session."
            } catch (e: Exception) {
                if (!kept || e.isRefusal) { error = NOT_SAVED; return@withLock }
                session = null
                if (!away) heardAway(at, spent)
                if (moved) book = book.copy(progress = BookProgress(at, finished))
                if (stopped) listen = null
                if (error == NOT_SAVED) error = null
            }
        } }
    }

    /** Adds [spent] to the listen kept on the phone, starting one if needed. */
    @OptIn(ExperimentalUuidApi::class)
    private fun heardAway(at: Long, spent: Long) {
        val now = wallClock()
        val before = listen ?: Listen(Uuid.random().toString(), book.id, episode != null, now - spent, now, told, told, book.durationMs, 0)
        val after = before.copy(ended = now, to = at, length = book.durationMs, listened = before.listened + spent)
        listen = after
        listened -= spent
        if (after.listened > 0) keep!!.listened(after)
    }

    /** Where this player leaves the book, which may not be saved yet. */
    val left get() = (book.progress ?: BookProgress(positionMs = 0, finished = false)).copy(positionMs = position)

    /** Chapters that arrived after an episode started playing. */
    fun learned(chapters: List<Chapter>) {
        if (chapters.isEmpty() || !book.chapters.isNullOrEmpty()) return
        book = book.copy(chapters = chapters.endingAt(book.durationMs))
        show()
    }

    /** After the listener changed the book's progress by hand. */
    fun changed(book: Book, restart: Boolean) {
        this.book = this.book.copy(progress = book.progress)
        if (restart) open(0, playing || wanted)
    }
}

private const val SYNC_EVERY = 15_000L
private const val NOT_SAVED = "Could not save your place. It is tried again while you listen."

internal fun monotonic(): () -> Long {
    val start = TimeSource.Monotonic.markNow()
    return { start.elapsedNow().inWholeMilliseconds }
}

internal val parlour.api.Track.isCopy get() = plan != null && plan.action != "DirectPlay"

/** Its address is a path in the app's download folder. */
internal val parlour.api.Track.isLocal get() = !streamUrl.startsWith("/")

internal val Book.resumePosition get() = progress?.takeUnless { it.finished }?.positionMs ?: 0

internal fun Book.chapterAt(position: Long) = chapters.orEmpty().lastOrNull { it.startMs <= position }

/** "1:02:05" or "4:09". */
internal fun clockTime(ms: Long): String {
    val seconds = ms.coerceAtLeast(0) / 1000
    fun two(n: Long) = n.toString().padStart(2, '0')
    return if (seconds >= 3600) "${seconds / 3600}:${two(seconds / 60 % 60)}:${two(seconds % 60)}"
        else "${seconds / 60}:${two(seconds % 60)}"
}

/** "3 h 20 min", "2 h", "12 min" or "45 s", as on the web. */
internal fun spokenLength(ms: Long): String {
    if (ms < 60_000) return "${ms.coerceAtLeast(0) / 1000} s"
    val minutes = (ms + 30_000) / 60_000
    return listOfNotNull("${minutes / 60} h".takeIf { minutes >= 60 }, "${minutes % 60} min".takeIf { minutes % 60 > 0 }).joinToString(" ")
}
