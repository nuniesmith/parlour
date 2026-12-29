package org.parlour.phone

import LiveScreen
import LiveState
import LiveTv
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.*
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.media3.common.*
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.*
import SideButton
import label
import onTv
import parlour.api.Channel
import parlour.api.TvOrder

/** A live stream's address, for a player. */
internal fun liveItem(url: String) = MediaItem.Builder().setUri(url).setMimeType(MimeTypes.APPLICATION_M3U8).build()

/** Paused too long, the stream has moved on: joins it where it is now. */
internal fun Player.rejoin(failure: PlaybackException): Boolean {
    if (failure.errorCode != PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW) return false
    seekToDefaultPosition()
    prepare()
    return true
}

/** Notices a live stream that has stopped arriving: the player waits for it. */
internal class Stall(private val lost: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val late = Runnable { lost() }
    private var waiting = false

    fun follow(player: Player) {
        val now = player.playWhenReady && player.playbackState == Player.STATE_BUFFERING
        if (now == waiting) return
        waiting = now
        if (now) main.postDelayed(late, 20_000) else main.removeCallbacks(late)
    }

    fun stop() { waiting = false; main.removeCallbacks(late) }
}

/** The kind of track nothing on this device decodes, in words. The server
 *  doesn't know this device's decoders, so it is asked to convert then. */
private fun Tracks.undecodable(): String? = listOf(C.TRACK_TYPE_VIDEO to "video", C.TRACK_TYPE_AUDIO to "sound").firstNotNullOfOrNull { (type, name) ->
    val all = groups.filter { it.type == type }
    if (all.isEmpty() || all.any { it.isSupported(true) }) null else {
        val codec = when (val mime = all.first().getTrackFormat(0).sampleMimeType) {
            MimeTypes.VIDEO_H264 -> "H.264"
            MimeTypes.VIDEO_H265 -> "HEVC (H.265)"
            MimeTypes.VIDEO_MPEG2 -> "MPEG-2"
            MimeTypes.AUDIO_AC3 -> "AC-3 (Dolby Digital)"
            MimeTypes.AUDIO_E_AC3, MimeTypes.AUDIO_E_AC3_JOC -> "E-AC-3 (Dolby Digital Plus)"
            else -> mime?.substringAfter('/')?.uppercase() ?: "in an unknown format"
        }
        "This channel's $name is $codec, which this device can't decode."
    }
}

/** The open TV screen. [LiveTv] (shared) picks and tunes the channel; this
 *  plays what it finds, and says when this device can't. */
@Stable
internal class Broadcast(api: Connection, first: Channel, private val player: Player, private val clock: () -> Long = SystemClock::elapsedRealtime) : LiveScreen, Player.Listener, OnTv {
    private val work = SupervisorJob()
    private val live = LiveTv(api.phone, api.base, first, CoroutineScope(Dispatchers.Main + work))
    private val stall = Stall { live.lost() }
    private var unable by mutableStateOf<String?>(null)
    private var pausedAt = 0L
    private var open = false

    var state by mutableStateOf(LiveState(null, first.label, true, null))
        private set
    /** The picture is moving. */
    var moving by mutableStateOf(false)
        private set
    var paused by mutableStateOf(false)
        private set
    val problem get() = unable ?: state.problem

    init { player.addListener(this) }

    fun start() { if (!open) { open = true; live.start(this) } }

    /** Lets go of the channel, so its tuner is free while nobody watches. */
    fun stop() { if (open) { open = false; live.close() } }

    fun close() { stop(); stall.stop(); player.removeListener(this); work.complete() }

    fun step(up: Boolean) = live.step(up)
    fun retry() = live.retry()

    override fun now() = (state.channel ?: Channel(id = "", name = state.label)).onTv(paused, loading = problem == null && !paused && !moving, problem)

    override fun take(order: TvOrder) = when (order.action) {
        "pause" -> if (!paused) toggle() else Unit
        "resume" -> if (problem != null) retry() else if (paused) toggle() else Unit
        else -> Unit
    }

    fun toggle() {
        if (problem != null || state.tuning) return
        if (player.playWhenReady) player.pause() else {
            // The server keeps 24 seconds.
            if (clock() - pausedAt > 20_000) player.seekToDefaultPosition()
            player.play()
        }
    }

    override fun show(state: LiveState) {
        if (state.tuning || state.label != this.state.label) unable = null
        this.state = state
    }

    override fun open(url: String) {
        unable = null
        player.setMediaItem(liveItem(url))
        player.prepare()
        player.play()
    }

    override fun shut() = player.stop()

    override fun onEvents(player: Player, events: Player.Events) {
        stall.follow(player)
        moving = player.isPlaying
        val held = !player.playWhenReady && player.playbackState in listOf(Player.STATE_BUFFERING, Player.STATE_READY)
        if (held && !paused) pausedAt = clock()
        paused = held
        if (moving) live.playing()
    }

    override fun onPlaybackStateChanged(state: Int) { if (state == Player.STATE_ENDED) live.lost() }

    override fun onPlayerError(error: PlaybackException) = when {
        player.rejoin(error) -> Unit
        error.errorCode in listOf(PlaybackException.ERROR_CODE_DECODER_INIT_FAILED, PlaybackException.ERROR_CODE_DECODING_FORMAT_EXCEEDS_CAPABILITIES,
            PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED) -> refuse("This device can't decode this channel.")
        else -> live.lost()
    }

    override fun onTracksChanged(tracks: Tracks) { if (unable == null) tracks.undecodable()?.let(::refuse) }

    /** Said only when the channel converted by the server doesn't play either. */
    private fun refuse(why: String) { if (!live.convert()) { unable = why; player.stop() } }
}

@Composable
internal fun LiveWatch(api: Connection, first: Channel, shown: (OnTv) -> Unit, exit: () -> Unit) {
    val context = LocalContext.current
    val player = remember {
        ExoPlayer.Builder(context).setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true).setHandleAudioBecomingNoisy(true).build()
    }
    DisposableEffect(player) { onDispose { player.release() } }
    val cast = remember { Broadcast(api, first, player) }
    LaunchedEffect(cast) { shown(cast) }
    Television(cast, player, exit)
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
internal fun Television(cast: Broadcast, player: Player, exit: () -> Unit) {
    val context = LocalContext.current
    val small = pictureInPicture(player)
    DisposableEffect(cast) { onDispose { cast.close() } }
    // Picture-in-picture doesn't stop the activity; closing its window does.
    LifecycleStartEffect(cast) {
        cast.start()
        onStopOrDispose { cast.stop() }
    }
    val state = cast.state
    val problem = cast.problem
    val channel = state.channel
    val now by now()

    // Away a little after the last touch or key, while the picture moves.
    var touches by remember { mutableIntStateOf(0) }
    var shown by remember { mutableStateOf(true) }
    val reader = remember { context.getSystemService(AccessibilityManager::class.java)?.isTouchExplorationEnabled == true }
    LaunchedEffect(touches, cast.moving, state.label) {
        shown = true
        if (cast.moving && !reader) { delay(6_000); shown = false }
    }
    fun step(up: Boolean) { touches++; if (channel == null || (if (up) channel.up else channel.down) != null) cast.step(up) }
    fun pause() { touches++; cast.toggle() }

    val remote = remember { FocusRequester() }
    if (isTv) LaunchedEffect(problem == null) { if (problem == null) remote.requestFocus() }
    val view = remember { PlayerView(context).apply { useController = false; this.player = player; keepScreenOn = true } }
    val keys = Modifier.onPreviewKeyEvent {
        // With a problem shown, up and down go between its buttons.
        val arrows = isTv && problem == null
        val act: (() -> Unit)? = when (it.key) {
            Key.ChannelUp, Key.PageUp -> ({ step(true) })
            Key.ChannelDown, Key.PageDown -> ({ step(false) })
            Key.DirectionUp -> if (arrows) ({ step(true) }) else null
            Key.DirectionDown -> if (arrows) ({ step(false) }) else null
            Key.DirectionCenter, Key.Enter -> if (arrows) ({ pause() }) else null
            Key.DirectionLeft, Key.DirectionRight -> if (arrows) ({ touches++ }) else null
            Key.MediaPlayPause, Key.MediaPlay, Key.MediaPause -> ({ pause() })
            else -> null
        }
        // Held down, a key repeats: that would pause and play over and over.
        if (act != null && it.type == KeyEventType.KeyDown && it.nativeKeyEvent.repeatCount == 0) act()
        act != null
    }
    Box(Modifier.fillMaxSize().background(Color.Black).then(keys).then(if (isTv) Modifier.focusRequester(remote).focusable() else Modifier)
        .then(if (small) Modifier else Modifier.safeDrawingPadding())) {
        AndroidView({ view }, Modifier.fillMaxSize())
        if (small) return@Box
        if (!isTv) Box(Modifier.fillMaxSize().clickable(remember { MutableInteractionSource() }, null, onClickLabel = "Show the controls") {
            if (shown && cast.moving && !reader) shown = false else touches++
        })
        if (state.tuning || problem == null && !cast.moving && !cast.paused) CircularProgressIndicator(Modifier.align(Alignment.Center))
        val controls = shown || cast.paused || problem != null
        if (controls && !isTv) Row(Modifier.fillMaxWidth().padding(8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            FilledTonalButton(exit) { Text("Back") }
            Spacer(Modifier.weight(1f))
            FilledTonalButton({ step(false) }, Modifier.semantics { contentDescription = "Channel down" }, enabled = channel == null || channel.down != null) { Text("CH −") }
            FilledTonalButton({ step(true) }, Modifier.semantics { contentDescription = "Channel up" }, enabled = channel == null || channel.up != null) { Text("CH +") }
        }
        if (controls && problem == null) Column(Modifier.align(Alignment.BottomStart).padding(if (isTv) 40.dp else 16.dp).widthIn(max = 440.dp).fillMaxWidth()
            .clip(RoundedCornerShape(12.dp)).background(Color(0xeb0b0e14)).padding(14.dp), Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(state.label, Modifier.weight(1f), Color.White, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (!isTv && !state.tuning && (cast.moving || cast.paused)) TextButton(::pause) { Text(if (cast.paused) "Play" else "Pause") }
                else if (isTv && cast.paused) Text("Paused", color = MaterialTheme.colorScheme.primary)
            }
            val on = channel?.now
            if (on != null) {
                Text(on.title, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Quiet(hours(on))
                Progress(on, now)
            } else if (channel != null) Quiet(if (channel.hasGuide == true) "Nothing listed now" else "No guide information")
            channel?.next?.let { Quiet("Next · ${startTime(it)} · ${it.title}", 2) }
            if (isTv) Quiet("Up and Down change the channel. Select pauses.")
        }
        if (problem != null) Column(Modifier.align(Alignment.Center).padding(16.dp).widthIn(max = 420.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xff0b0e14)).padding(16.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            Text(state.label, color = Color.White, style = MaterialTheme.typography.titleMedium)
            Text(problem, color = Color.White, textAlign = TextAlign.Center)
            Button(cast::retry, Modifier.remoteFocus(true)) { Text("Try again") }
            channel?.up?.let { next -> SideButton({ step(true) }, Modifier.remoteFocus()) { Text("Next channel: ${next.label}") } }
        }
    }
}
