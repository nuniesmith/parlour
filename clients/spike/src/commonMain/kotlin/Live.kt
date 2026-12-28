@file:OptIn(kotlin.time.ExperimentalTime::class)

import androidx.compose.runtime.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import parlour.api.*
import kotlin.time.Clock
import kotlin.time.Instant

internal const val HOUR = 3_600_000L

internal fun millis(time: String) = Instant.parse(time).toEpochMilliseconds()
internal fun isoTime(millis: Long) = Instant.fromEpochMilliseconds(millis).toString()
internal fun wallClock() = Clock.System.now().toEpochMilliseconds()

/** "101 Harbour News", or the name alone. */
val Channel.label get() = listOfNotNull(number, name).joinToString(" ")

internal fun Programme.airing(now: Long) = millis(startsAt) <= now && now < millis(endsAt)

/** How far through a programme [now] is, 0 to 1. */
fun Programme.progress(now: Long): Float {
    val start = millis(startsAt)
    val length = millis(endsAt) - start
    return if (length <= 0) 0f else ((now - start).toFloat() / length).coerceIn(0f, 1f)
}

/** The part of a programme that falls inside [span], or null. */
internal fun Programme.within(span: LongRange): LongRange? {
    val start = maxOf(millis(startsAt), span.first)
    val end = minOf(millis(endsAt), span.last)
    return if (end > start) start..end else null
}

/** The days a guide reaching [lastEnd] offers: today, then each later day it
 *  has programmes on. [midnight]: when the day that many days from today
 *  starts here; a day can last 23 or 25 hours. */
internal fun guideDays(lastEnd: Long?, midnight: (Int) -> Long): List<LongRange> =
    (0 until 8).map { midnight(it)..midnight(it + 1) }.filterIndexed { i, day -> i == 0 || lastEnd != null && lastEnd > day.first }

/** What the guide shows of a day: all of a later one; today from the half
 *  hour before now, and at least three hours. */
internal fun shownSpan(day: LongRange, now: Long): LongRange {
    if (now !in day) return day
    val half = HOUR / 2
    val from = maxOf(day.first, now / half * half - half)
    return from..maxOf(day.last, from + 3 * HOUR)
}

/** What plays a live stream: the TV screen, or the phone's speaker. */
interface LiveOutput {
    /** Plays from the newest part. */
    fun open(url: String)
    /** Stops, and lets go of the stream so its tuner can be freed. */
    fun shut()
}

/** Keeps one live channel or station playing, by the web players' rules:
 *  watching is a session with no saved place; a stream that stops is asked
 *  for again, at most once a minute; an administrator's stop stays stopped.
 *  [clock]: the time of day, which goes on while a locked phone sleeps. */
internal class Tuner(
    private val api: Phone, private val origin: String, private val output: LiveOutput, private val scope: CoroutineScope,
    private val clock: () -> Long = ::wallClock, private val changed: () -> Unit = {},
) {
    private class Session(val channel: String) {
        var id: String? = null
        var reports: Job? = null
    }

    var tuning by mutableStateOf(false)
        private set
    /** Why nothing plays, in words to show. */
    var problem by mutableStateOf<String?>(null)
        private set

    private var session: Session? = null
    private var opening: Job? = null
    private var lastRestart: Long? = null
    /** This device can't decode the channel, so the server converts it (D151). */
    private var converting = false
    private val order = Mutex()

    /** Leaves what plays now for the channel [find] answers. */
    fun tune(find: suspend () -> String) {
        stop()
        lastRestart = null
        converting = false
        begin(find)
    }

    private fun begin(find: suspend () -> String) {
        problem = null
        tuning = true
        opening = scope.launch {
            try {
                val channel = find()
                val plan = onceBack { api.live(channel, converting) }
                session = Session(plan.channelId)
                output.open(origin + plan.streamUrl)
            } catch (e: CancellationException) { throw e }
            catch (e: TransportError) { problem = e.message }
            catch (_: Exception) { problem = "It could not be started. Check the connection and try again." }
            tuning = false
            changed()
        }
        changed()
    }

    /** What [ask] answers. A server that is away is asked again for a minute, and no later:
     *  every update starts it again (D178). */
    suspend fun <T> onceBack(ask: suspend () -> T): T {
        val until = clock() + AWAY_FOR
        while (true) try { return ask() } catch (e: Unreachable) {
            delay(2_000)
            if (clock() > until) throw e
        }
    }

    /** The output is playing. The first time, that starts the session. */
    fun playing() {
        val current = session ?: return
        if (current.reports != null) return
        current.reports = scope.launch { while (true) { report(current); delay(REPORT_EVERY) } }
    }

    /** The stream ended or failed. An administrator's stop looks the same, so
     *  the server is asked about the session first. */
    fun lost() {
        val current = session ?: return
        if (tuning) return
        tuning = true
        changed()
        opening = scope.launch {
            if (current.id != null) report(current)
            if (session !== current) return@launch
            end(current)
            val last = lastRestart
            if (last != null && clock() - last < RESTART_GAP) {
                problem = "It stopped playing."
                tuning = false
                changed()
            } else {
                lastRestart = clock()
                begin { current.channel }
            }
        }
    }

    /** This device can't decode the channel: asks for it converted. False when it already is. */
    fun convert(): Boolean {
        val current = session ?: return tuning
        if (converting) return false
        converting = true
        end(current)
        begin { current.channel }
        return true
    }

    /** Stops playing. What went wrong before stays shown. */
    fun stop() {
        opening?.cancel()
        tuning = false
        session?.let(::end)
        changed()
    }

    private fun end(ended: Session) {
        session = null
        ended.reports?.cancel()
        output.shut()
        // After a start that is still on its way, so none is left open.
        scope.launch { order.withLock {
            val id = ended.id ?: return@withLock
            try { api.watched(ended.channel, id, stopped = true) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* The server drops it by itself after a while. */ }
        } }
    }

    private suspend fun report(current: Session) = withContext(NonCancellable) { order.withLock {
        if (session !== current) return@withLock
        try { current.id = api.watched(current.channel, current.id) }
        catch (_: StoppedByAdmin) {
            current.id = null
            problem = "An administrator stopped this."
            stop()
        } catch (_: Exception) { /* The next report tries again. */ }
    } }
}

private const val REPORT_EVERY = 10_000L
private const val RESTART_GAP = 60_000L
private const val AWAY_FOR = 60_000L

/** What the live TV screen shows. */
data class LiveState(
    /** Null until its guide and neighbours are known. */
    val channel: Channel?,
    val label: String,
    val tuning: Boolean,
    val problem: String?,
)

interface LiveScreen : LiveOutput {
    fun show(state: LiveState)
}

/** The open live TV screen: one channel at a time, with channel up and down
 *  in the library's order. */
class LiveTv(private val api: Phone, origin: String, first: Channel, private val scope: CoroutineScope) : LiveOutput {
    private val tuner = Tuner(api, origin, this, scope, changed = ::show)
    private var screen: LiveScreen? = null
    private var id = first.id
    private var label = first.label
    private var channel: Channel? = null
    /** Channel presses not yet taken: + for up, − for down. */
    private var steps = 0
    private var finding = false
    private var guide: Job? = null

    fun start(screen: LiveScreen) {
        this.screen = screen
        guide = scope.launch { while (true) { delay(GUIDE_CHECK); refresh() } }
        tune()
    }

    fun retry() = tune()
    fun playing() = tuner.playing()
    fun lost() = tuner.lost()
    fun convert() = tuner.convert()

    /** Presses made while a channel loads step on from it, without starting
     *  the channels passed over. */
    fun step(up: Boolean) {
        steps += if (up) 1 else -1
        if (!finding) tune()
    }

    fun close() {
        guide?.cancel()
        tuner.stop()
        screen = null
    }

    private fun tune() {
        finding = true
        tuner.tune {
            try { find() } finally { finding = false; steps = 0 }
        }
    }

    private suspend fun find(): String {
        while (true) {
            val here = channel ?: tuner.onceBack { api.channel(id) }.also { channel = it; label = it.label; show() }
            if (steps == 0) return id
            val to = if (steps > 0) here.up else here.down
            steps -= if (steps > 0) 1 else -1
            if (to == null) return id
            id = to.id; label = to.label; channel = null
            show()
        }
    }

    /** Now and next move on when a programme ends. */
    private suspend fun refresh() {
        val shown = channel ?: return
        val ends = shown.now?.endsAt ?: shown.next?.startsAt ?: return
        if (millis(ends) > wallClock()) return
        try { api.channel(shown.id).let { if (channel?.id == it.id) { channel = it; show() } } }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* Tried again at the next check. */ }
    }

    private fun show() { screen?.show(LiveState(channel, label, tuner.tuning, tuner.problem)) }

    override fun open(url: String) { screen?.open(url) }
    override fun shut() { screen?.shut() }
}

private const val GUIDE_CHECK = 15_000L

/** Plays one radio station, also while the phone is locked. Live sound has no
 *  place to go back to, so pausing stops it and playing tunes in again. */
class RadioPlayer(private val api: Phone, val station: Station, origin: String, private val speaker: Speaker, private val scope: CoroutineScope) :
    SpeakerEvents, LiveOutput {
    private val tuner = Tuner(api, origin, this, scope)
    var playing by mutableStateOf(false)
        private set
    /** What the station says it is playing. */
    var title by mutableStateOf(station.nowPlaying.line)
        private set
    val tuning get() = tuner.tuning
    val problem get() = tuner.problem
    private var titles: Job? = null
    private var pictured = false

    init { speaker.listen(this, 0) }

    fun toggle() = if (playing || tuning) tuner.stop() else play()

    fun play() = tuner.tune { station.id }

    fun close() {
        titles?.cancel()
        speaker.listen(null, 0)
        tuner.stop()
        speaker.close()
    }

    override fun open(url: String) {
        speaker.live(url)
        show()
        if (!pictured) station.logoUrl?.let { logo -> pictured = true; scope.launch {
            try { speaker.cover(api.picture(logo)) } catch (e: CancellationException) { throw e } catch (_: Exception) {}
        } }
    }
    override fun shut() = speaker.pause()

    override fun playing(now: Boolean) {
        if (now == playing) return
        playing = now
        show()
        titles?.cancel()
        if (now) {
            tuner.playing()
            titles = scope.launch { while (true) { ask(); delay(TITLE_EVERY) } }
        // Another app's sound, or unplugged headphones.
        } else if (!tuning) tuner.stop()
    }

    private suspend fun ask() {
        try { title = api.onAir(station.id).line; show() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The title from before stays. */ }
    }

    private fun show() = speaker.station(station.name, title, playing)

    override fun ended() = tuner.lost()
    override fun failed() = tuner.lost()
    override fun remotePlay() { if (!playing && !tuning) play() }
    override fun remotePause() = tuner.stop()
    override fun remoteSkip(seconds: Int) {}
    override fun remoteSeek(position: Long) {}
}

private const val TITLE_EVERY = 10_000L

/** The title to show, or null: a blank one says nothing. */
internal val OnAir?.line get() = this?.title?.trim()?.ifEmpty { null }
