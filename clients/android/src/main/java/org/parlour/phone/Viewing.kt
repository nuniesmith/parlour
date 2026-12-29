package org.parlour.phone

import PLAIN_CAPS
import PlaybackReports
import PlayerGuide
import Step
import StoppedByAdmin
import kept
import onTv
import within
import android.net.Uri
import android.os.SystemClock
import androidx.compose.runtime.*
import androidx.media3.common.*
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.selects.onTimeout
import kotlinx.coroutines.selects.select
import kotlinx.serialization.json.*
import parlour.api.Plan
import parlour.api.Started
import parlour.api.TvOrder
import parlour.api.Video
import java.io.File
import java.io.IOException

private const val TICK = 200L
private const val REPORT_EVERY = 10_000L
private val PLAIN = Json.parseToJsonElement(PLAIN_CAPS).jsonObject

private fun Plan.media(base: String?, caption: String?, file: (String) -> File): MediaItem {
    fun source(path: String): Uri {
        if (kept) return Uri.fromFile(file(path))
        require(path.startsWith("/api/v1/"))
        return Uri.parse(base + path)
    }
    val captions = subtitles.mapNotNull { track ->
        val url = track.url ?: return@mapNotNull null
        MediaItem.SubtitleConfiguration.Builder(source(url)).setMimeType(MimeTypes.TEXT_VTT).setId(track.id)
            .setLanguage(track.language).setLabel(track.title ?: track.language)
            .setSelectionFlags(if (track.id == caption) C.SELECTION_FLAG_DEFAULT else 0).build()
    }
    return MediaItem.Builder().setUri(source(streamUrl)).setSubtitleConfigurations(captions)
        .apply { if (streamKind == "hls") setMimeType(MimeTypes.APPLICATION_M3U8) }.build()
}

/** [moved]: false when the player still stands where it last reported. The saved place then stays as it is. */
private fun Plan.report(position: Long, session: String?, moved: Boolean) = buildJsonObject {
    put("item_id", itemId); put("file_id", fileId); put("position_ms", position)
    if (!moved) put("moved", false)
    durationMs?.let { put("duration_ms", it) }
    transcodeId?.let { put("transcode_id", it) }
    if (session == null) put("client_name", "Parlour Android") else put("session_id", session)
}

/** One open player: the title and the parts, episodes or rest of a playlist that follow it. [run] is the
 *  only coroutine that changes the stream, so a new episode, another audio
 *  track and a lost address never overlap. The screen's buttons queue here. */
@Stable
internal class Viewing(
    private val accounts: Accounts,
    private val server: String,
    first: Video,
    private val player: Player,
    private val clock: () -> Long = SystemClock::elapsedRealtime,
    /** The sign-in in use. What its downloads hold plays from [file], also without the server. */
    private val here: Connection? = null,
    private val file: (String) -> File = ::File,
    /** A file of the edition to play (D158), or of the part that plays (D159). */
    private var edition: String? = null,
    /** The playlist it plays from (D189). */
    private val list: List<Video> = emptyList(),
    /** What this device decodes, asked once. */
    private val caps: suspend () -> JsonObject,
) : Player.Listener, OnTv {
    var plan by mutableStateOf<Plan?>(null); private set
    var step by mutableStateOf(Step()); private set
    /** What follows, in a word and by its name. */
    var next by mutableStateOf(""); private set
    var nextLine by mutableStateOf(""); private set
    var loading by mutableStateOf(true); private set
    var error by mutableStateOf<String?>(null); private set
    var notice by mutableStateOf<String?>(null); private set
    var unsaved by mutableStateOf(false); private set
    var stoppedByAdmin by mutableStateOf(false); private set
    /** The audio track that plays, by its stream index. */
    var heard by mutableStateOf<Int?>(null); private set

    /** The app is off screen, and not in picture-in-picture. Nothing starts then. */
    var away = false
        set(value) { field = value; if (value) player.pause() }

    private val actions = Channel<suspend () -> Unit>(Channel.UNLIMITED)
    private var guide: PlayerGuide? = null
    private var video = first
    private val item get() = video.id
    private var part: Int? = null
    private var api: Connection? = null
    private var failed = emptySet<String>()
    /** The device failed at a stream it said it decodes, so the server converts from there on. */
    private var plain = false
    /** Where the server last refused to go on with a stream, and when. */
    private var broke: Pair<Long, Long>? = null
    private var session: String? = null
    /** Reports for a title that plays from the device. */
    private var kept: PlaybackReports? = null
    private var position: Long? = null
    /** The file and the place in it that were last saved. A player that stands still, or is closed
     *  hours later, doesn't save it again: another device may have moved on since. */
    private var saved: Pair<String, Long>? = null
    private var placing = false
    private var reported: Long? = null
    private var beat: Job? = null
    private var pausedTicks = 0
    private var refused: String? = null
    private var noticeUntil = 0L
    private var over = false
    private val sheets = mutableMapOf<String, ByteArray>()

    init { player.addListener(this) }

    fun touched() { guide?.interaction() }

    override fun now() = video.onTv(player.currentPosition, paused = !player.playWhenReady || step.asking, loading = loading || player.playbackState == Player.STATE_BUFFERING,
        problem = if (stoppedByAdmin) StoppedByAdmin().message else error ?: "Still watching?".takeIf { step.asking }, length = plan?.durationMs, next = plan?.run { nextPart ?: nextEpisode } != null)

    override fun take(order: TvOrder) {
        touched()
        when (order.action) {
            "pause" -> player.pause()
            "resume" -> if (error != null) retry() else if (step.asking) playNow() else player.play()
            "seek" -> order.positionMs?.let(player::seekTo)
            "next" -> act { if (plan?.run { nextPart ?: nextEpisode } != null) { guide?.playNow(); roll() } }
        }
    }

    fun skip() = act { guide?.let { it.interaction(); apply(it.skip(player.currentPosition)) } }
    fun playNow() = act { if (guide?.playNow() == true) roll() }
    fun cancel() = act { guide?.cancel() }
    fun listen(track: Int) = act { if (track != heard) change(track) }
    fun retry() {
        actions.trySend {
            if (error != null) { error = null; failed = emptySet(); load(position, true) }
        }
    }
    private fun act(action: suspend () -> Unit) { actions.trySend { if (error == null) action() } }

    /** Plays until the last episode ends, an admin stops it, or it is
     *  cancelled by leaving. The place is saved in every case. */
    @OptIn(ExperimentalCoroutinesApi::class)
    suspend fun run() = coroutineScope {
        try {
            load(null, true)
            while (!over && !stoppedByAdmin) {
                val action = select<(suspend () -> Unit)?> {
                    actions.onReceive { it }
                    onTimeout(TICK) { null }
                }
                action?.invoke()
                if (!over && !stoppedByAdmin && error == null) tick(this)
            }
            if (stoppedByAdmin) player.stop()
        } finally { withContext(NonCancellable) { finish() } }
    }

    /** A sheet of time bar pictures. Its address carries its own token. */
    suspend fun sheet(path: String) = sheets[path] ?: api?.let { it.picture(it.base + path) }?.also { sheets[path] = it }

    // Streams

    private suspend fun ask(link: Connection, audio: Int?) = link.read<Plan>(
        "items/$item/playback-info?client=android" + audio?.let { "&audio=$it" }.orEmpty() +
            edition?.let { "&file_id=$it" }.orEmpty() + part?.let { "&part=$it" }.orEmpty(), if (plain) PLAIN else caps())

    /** Asks for [item]'s stream, trying each saved address once. */
    private suspend fun load(at: Long?, play: Boolean) {
        loading = true
        step = Step()
        here?.keep?.plan(item, edition)?.let { plan ->
            kept = PlaybackReports(here.phone, plan, here.keep)
            return show(plan, null, at, play)
        }
        while (true) try {
            val link = api?.takeIf { it.base !in failed } ?: accounts.connect(server, failed).of(here?.profile).also { api = it }
            show(ask(link, heard), link, at, play)
            return
        } catch (e: CancellationException) { throw e }
        catch (_: IOException) {
            if (!elsewhere()) return giveUp("Playback stopped. Check your connection or choose another title.")
        } catch (e: Exception) { return giveUp(message(e)) }
    }

    /** Gives up on this address. False when there was none left to try.
     *  [api] stays until another one answers: it may still take the last report. */
    private fun elsewhere(): Boolean {
        val base = api?.base
        if (base == null || base in failed) return false
        failed = failed + base
        return true
    }

    private fun show(answer: Plan, link: Connection?, at: Long?, play: Boolean) {
        val next = answer.within(list)
        val same = plan?.itemId == next.itemId && plan?.part == next.part
        next.part?.let { edition = next.fileId; part = it.index }
        if (!same) sheets.clear()
        // Captions chosen during this title stay; a new one starts with the profile's.
        val media = next.media(link?.base, (if (same) caption() else null) ?: next.defaultSubtitleId, file)
        val start = at ?: next.resumePositionMs
        guide.let { if (it == null) guide = PlayerGuide(next) else if (!same) it.begin(next) }
        this.next = guide?.next.orEmpty()
        nextLine = guide?.nextLine.orEmpty()
        plan = next
        heard = next.audioStreamIndex
        placing = next.streamKind == "file"
        position = start
        pausedTicks = 0
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon().clearOverrides()
            .setPreferredAudioLanguage(next.audioStreams?.firstOrNull { it.streamIndex == next.audioStreamIndex }?.language)
            .apply { if (!same) setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false) }.build()
        player.setMediaItem(media, start)
        player.prepare()
        player.playWhenReady = play && !away
        loading = false
        while (actions.tryReceive().isSuccess) { /* Meant for the stream before. */ }
    }

    /** The server's caption track on screen, if one is. Media3 puts the
     *  source's number before the ID. */
    private fun caption() = player.currentTracks.groups.firstOrNull { it.type == C.TRACK_TYPE_TEXT && it.isSelected }
        ?.let { it.getTrackFormat(0).id?.substringAfter(':') }?.takeIf { id -> plan?.subtitles.orEmpty().any { it.id == id } }

    /** A whole file carries every audio track, so the player picks the plan's.
     *  A track chosen in the player's own settings is followed here. */
    override fun onTracksChanged(tracks: Tracks) {
        val plan = plan?.takeIf { it.streamKind == "file" } ?: return
        val sounds = tracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }
        val streams = plan.audioStreams.orEmpty()
        // The player leaves out codecs it doesn't know, and then the places differ.
        if (sounds.isEmpty() || sounds.size != streams.size) return
        if (placing) {
            placing = false
            if (plan.audioStreamIndex?.let(::pick) == true) return
        }
        streams.getOrNull(sounds.indexOfFirst { it.isSelected })?.let { heard = it.streamIndex }
    }

    /** Has the player use another sound of the whole file. False when it already does, or can't. */
    private fun pick(track: Int): Boolean {
        val sounds = player.currentTracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }
        val streams = plan?.audioStreams.orEmpty()
        val wanted = sounds.takeIf { it.size == streams.size }?.getOrNull(streams.indexOfFirst { it.streamIndex == track }) ?: return false
        if (wanted.isSelected) return false
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setOverrideForType(TrackSelectionOverride(wanted.mediaTrackGroup, 0)).build()
        return true
    }

    /** Another audio track (D121): a new stream in the same session. The
     *  place is saved first, because the server prepares the stream from
     *  there. If this fails, the old stream goes on. */
    private suspend fun change(track: Int) {
        if (kept != null) { pick(track); return }
        val link = api ?: return
        loading = true
        beat?.join()
        position = player.currentPosition
        if (session != null) save()
        if (stoppedByAdmin) return
        try { show(ask(link, track), link, player.currentPosition, player.playWhenReady) }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) {
            loading = false
            say("Could not change the audio track.")
        }
    }

    // The playhead

    private suspend fun tick(scope: CoroutineScope) {
        refused?.let { refused = null; return giveUp(it) }
        player.playerError?.let { return broken(it) }
        val state = player.playbackState
        val ended = state == Player.STATE_ENDED
        val now = clock()
        val at = player.currentPosition.also { position = it }
        if (now >= noticeUntil) notice = null
        pausedTicks = if (player.playWhenReady) 0 else pausedTicks + 1
        // Still paused a tick later: somebody paused it.
        val paused = pausedTicks == 2 && !ended
        if (paused) touched()
        // The first report starts the session, only once there is something to play (R21-03).
        val due = reported.let { it == null || now - it >= REPORT_EVERY || paused }
        if (due && (session != null || state == Player.STATE_READY) && beat?.isActive != true) {
            reported = now
            beat = scope.launch { withContext(NonCancellable) { save() } }
        }
        // Waiting for the stream isn't watching: no countdown and no automatic skip.
        if (!away) guide?.let { apply(it.step(now, at, player.playWhenReady && state == Player.STATE_READY, ended)) }
    }

    private suspend fun apply(next: Step) {
        next.skipTo?.let { player.seekTo(it); position = it }
        next.notice?.let(::say)
        when {
            next.roll -> roll()
            next.end -> { place(true); over = true }
            else -> step = next
        }
    }

    private fun place(ended: Boolean) { position = guide?.lastPosition(player.currentPosition, ended) }

    /** Plays the film's next part, or the next title, in this same player. */
    private suspend fun roll() {
        val next = plan?.nextPart
        val episode = if (next == null) plan?.nextEpisode ?: return else null
        place(player.playbackState == Player.STATE_ENDED)
        player.pause()
        step = Step()
        loading = true
        say("Starting $nextLine…")
        finish()
        if (stoppedByAdmin) return
        edition = next?.fileId
        part = next?.index
        // The parts of a film have the same sounds.
        if (episode != null) { video = episode; heard = null }
        position = null
        failed = emptySet()
        load(null, true)
    }

    private suspend fun broken(failure: PlaybackException) {
        // An admin's stop revokes the stream, which can fail before the next
        // report. Ask the session before trying another address.
        beat?.join()
        if (session != null) save()
        if (stoppedByAdmin) return
        refused = null
        val network = failure.errorCode in listOf(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT, PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS)
        when {
            !network && !plain && kept == null -> { plain = true; load(position, player.playWhenReady) }
            !network -> giveUp("Cannot play this stream (${failure.errorCodeName}).")
            // It ends a conversion that nobody asks for, as during a long pause (D176).
            failure.errorCode == PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS &&
                broke?.let { (place, at) -> (position ?: 0) - place in 0..10_000 && clock() - at < 100_000 } != true -> {
                broke = (position ?: 0) to clock()
                load(position, player.playWhenReady)
            }
            elsewhere() -> load(position, player.playWhenReady)
            else -> giveUp("Playback stopped. Check your connection or choose another title.")
        }
    }

    private suspend fun giveUp(text: String) {
        player.pause()
        step = Step()
        loading = false
        error = text
        finish()
    }

    private fun say(text: String) { notice = text; noticeUntil = clock() + 4_000 }

    // Reports

    private suspend fun save() {
        val plan = plan ?: return
        val at = position ?: return
        kept?.let { if (it.event(at, false)) stoppedByAdmin = true; return }
        val link = api ?: return
        try {
            val open = session
            val report = plan.report(at, open, plan.fileId to at != saved)
            if (open == null) session = link.read<Started>("playback/start", report).sessionId
            else link.bytes("playback/progress", report)
            saved = plan.fileId to at
            unsaved = false
        } catch (_: StoppedByAdmin) { session = null; stoppedByAdmin = true } // Its place was saved.
        catch (_: IOException) { unsaved = true }
        catch (e: Exception) { refused = message(e) }
    }

    /** Ends the session at [position]. A lost report keeps nobody waiting. */
    private suspend fun finish() {
        beat?.join()
        reported = null
        kept?.let { reports ->
            kept = null
            position?.let { reports.event(it, true) }
            return
        }
        val open = session ?: return
        session = null
        val plan = plan ?: return
        val link = api ?: return
        val at = position ?: return
        try { link.bytes("playback/stopped", plan.report(at, open, plan.fileId to at != saved)) }
        catch (_: IOException) { unsaved = true }
        catch (_: HttpFailure) { unsaved = true }
    }
}
