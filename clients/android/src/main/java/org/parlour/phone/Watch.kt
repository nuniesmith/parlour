package org.parlour.phone

import android.app.PictureInPictureParams
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Rect
import android.hardware.display.DisplayManager
import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaCodecList
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Rational
import android.view.Display
import android.view.Display.HdrCapabilities
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.media3.common.*
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.mediacodec.MediaCodecUtil
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import androidx.media3.session.MediaSession
import androidx.media3.ui.DefaultTimeBar
import androidx.media3.ui.PlayerView
import androidx.media3.ui.TimeBar
import clockTime
import java.util.Locale
import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import parlour.api.AudioTrack
import parlour.api.Thumbnails
import parlour.api.Video

/** Android's name for each video codec, the server's, and the profiles that hold 10 bits. */
private val VIDEO = listOf(
    Triple(MimeTypes.VIDEO_H264, "h264", listOf(CodecProfileLevel.AVCProfileHigh10)),
    Triple(MimeTypes.VIDEO_H265, "hevc", listOf(CodecProfileLevel.HEVCProfileMain10, CodecProfileLevel.HEVCProfileMain10HDR10)),
    Triple(MimeTypes.VIDEO_VP9, "vp9", listOf(CodecProfileLevel.VP9Profile2, CodecProfileLevel.VP9Profile2HDR)),
    Triple(MimeTypes.VIDEO_AV1, "av1", listOf(CodecProfileLevel.AV1ProfileMain10, CodecProfileLevel.AV1ProfileMain10HDR10)))

/** What this device decodes and shows, for the server to plan with, and the largest picture.
 *  Only its video chips count: Android's own decoders list more, and are too slow for a film.
 *  They stand in for H.264 where there is no chip at all, as in an emulator. */
@Suppress("DEPRECATION")
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal fun capabilities(context: Context): Pair<JsonObject, Pair<Int, Int>?> {
    fun decoders(type: String) = MediaCodecUtil.getDecoderInfos(type, false, false)
    val chips = VIDEO.associateWith { (type, name) -> decoders(type).let { all ->
        all.filter { it.hardwareAccelerated }.ifEmpty { if (name == "h264") all else emptyList() }
    } }.filterValues { it.isNotEmpty() }
    val video = chips.keys.map { it.second }
    val tenBit = chips.filter { (codec, all) -> all.any { chip -> chip.profileLevels.any { it.profile in codec.third } } }.keys.map { it.second }
    val audio = mapOf("audio/mp4a-latm" to "aac", "audio/ac3" to "ac3", "audio/eac3" to "eac3",
        "audio/opus" to "opus", "audio/mpeg" to "mp3", "audio/flac" to "flac").filterKeys { decoders(it).isNotEmpty() }.values.toList()
    val size = listOf(7680 to 4320, 3840 to 2160, 1920 to 1080, 1280 to 720, 854 to 480)
        .firstOrNull { (w, h) -> chips.values.flatten().any { it.capabilities?.videoCapabilities?.isSizeSupported(w, h) == true } }
    val screen = context.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
        ?.hdrCapabilities?.supportedHdrTypes ?: intArrayOf()
    val hdr = listOfNotNull("hdr10".takeIf { HdrCapabilities.HDR_TYPE_HDR10 in screen }, "hlg".takeIf { HdrCapabilities.HDR_TYPE_HLG in screen },
        "dolby_vision".takeIf { HdrCapabilities.HDR_TYPE_DOLBY_VISION in screen && decoders(MimeTypes.VIDEO_DOLBY_VISION).isNotEmpty() })
    fun codecs(container: String? = null) = buildJsonObject {
        container?.let { put("container", it) }
        put("video", wire.encodeToJsonElement(video)); put("audio", wire.encodeToJsonElement(audio))
    }
    return buildJsonObject {
        putJsonObject("caps") {
            putJsonArray("direct") { add(codecs("mp4")); add(codecs("matroska")) }
            put("hls", codecs()); put("hardware_hevc", "hevc" in video)
            put("ten_bit", wire.encodeToJsonElement(tenBit)); put("hdr", wire.encodeToJsonElement(hdr))
            size?.let { put("max_width", it.first); put("max_height", it.second) }
        }
    } to size
}

/** Android 8.1 and later must play FLAC. Older ones, such as Fire OS 5 and 6, may not. */
internal val playsFlac by lazy { MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.any { !it.isEncoder && "audio/flac" in it.supportedTypes } }

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal fun phoneBuffer() = DefaultLoadControl.Builder()
    .setBufferDurationsMs(50_000, 120_000, 2_500, 5_000)
    .setPrioritizeTimeOverSizeThresholds(true).build()

internal fun TrackSelectionParameters.phoneLimits(size: Pair<Int, Int>?, cellular: Boolean) =
    buildUpon().apply {
        size?.let { setMaxVideoSize(it.first, it.second) }
        setMaxVideoBitrate(if (cellular) 4_000_000 else Int.MAX_VALUE)
    }.build()

/** A stream that is still being made answers 503 until its first segments
 *  exist. Its playlist is asked for again for two minutes, as on iOS. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal class WaitForStream : DefaultLoadErrorHandlingPolicy() {
    override fun getMinimumLoadableRetryCount(dataType: Int) =
        if (dataType == C.DATA_TYPE_MANIFEST) 120 else super.getMinimumLoadableRetryCount(dataType)

    override fun getRetryDelayMsFor(error: LoadErrorHandlingPolicy.LoadErrorInfo): Long {
        val preparing = (error.exception as? HttpDataSource.InvalidResponseCodeException)?.responseCode == 503
        return when {
            error.mediaLoadData.dataType != C.DATA_TYPE_MANIFEST -> super.getRetryDelayMsFor(error)
            preparing && error.errorCount <= 120 -> 1_000
            error.errorCount > DEFAULT_MIN_LOADABLE_RETRY_COUNT -> C.TIME_UNSET
            else -> super.getRetryDelayMsFor(error)
        }
    }
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
internal fun Watch(accounts: Accounts, server: String, video: Video, edition: String?, here: Connection?, list: List<Video>, shown: (OnTv) -> Unit, exit: () -> Unit) {
    val context = LocalContext.current
    val player = remember {
        val buffer = if (isTv) DefaultLoadControl.Builder()
            .setTargetBufferBytes(32 * 1024 * 1024)
            .setBufferDurationsMs(15_000, 45_000, 2_500, 5_000).build() else phoneBuffer()
        ExoPlayer.Builder(context).setLoadControl(buffer)
            .setMediaSourceFactory(DefaultMediaSourceFactory(context).setLoadErrorHandlingPolicy(WaitForStream()))
            // Another app's sound pauses the video, which can now play outside the app.
            .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA)
                .setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
            .setHandleAudioBecomingNoisy(true).build()
    }
    val connectivity = remember { context.getSystemService(ConnectivityManager::class.java)!! }
    DisposableEffect(player) {
        fun limit(caps: NetworkCapabilities?, size: Pair<Int, Int>? = null) {
            if (!player.isReleased) player.trackSelectionParameters = player.trackSelectionParameters
                .phoneLimits(size, caps?.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) == true)
        }
        limit(connectivity.getNetworkCapabilities(connectivity.activeNetwork))
        val network = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = limit(caps)
        }
        connectivity.registerDefaultNetworkCallback(network, Handler(Looper.getMainLooper()))
        onDispose {
            connectivity.unregisterNetworkCallback(network)
            player.release()
        }
    }
    val viewing = remember {
        var known: JsonObject? = null
        Viewing(accounts, server, video, player, edition = edition, list = list, here = here, file = { Downloads.of(context).file(it) }) {
            known ?: withContext(Dispatchers.Default) { capabilities(context) }.let { (caps, size) ->
                player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                    .apply { size?.let { setMaxVideoSize(it.first, it.second) } }.build()
                caps.also { known = it }
            }
        }
    }
    LaunchedEffect(viewing) { shown(viewing) }
    Screen(viewing, player, exit)
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
internal fun Screen(viewing: Viewing, player: Player, exit: () -> Unit) {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val small = pictureInPicture(player)
    val leave by rememberUpdatedState({
        // A picture-in-picture window would otherwise go on, showing Home.
        if (small) activity?.moveTaskToBack(true)
        exit()
    })
    LaunchedEffect(viewing) {
        viewing.run()
        if (!viewing.stoppedByAdmin) leave()
    }
    // Picture-in-picture doesn't stop the activity; closing its window does.
    LifecycleStartEffect(viewing) {
        viewing.away = false
        // For the buttons of a headset, a keyboard and the picture-in-picture window.
        val session = MediaSession.Builder(context, player).setId("video").build()
        onStopOrDispose { session.release(); viewing.away = true }
    }
    if (viewing.stoppedByAdmin) {
        AdminStopNotice(exit)
        return
    }

    var controls by remember { mutableStateOf(false) }
    var choosing by remember { mutableStateOf(false) }
    var scrub by remember { mutableStateOf<Scrub?>(null) }
    val audio = remember { android.widget.Button(context, null, android.R.attr.borderlessButtonStyle).apply {
        text = "Audio"
        isAllCaps = false
        setTextColor(android.graphics.Color.WHITE)
        setOnClickListener { choosing = true }
    } }
    val view = remember {
        object : PlayerView(context) {
            override fun dispatchTouchEvent(event: MotionEvent): Boolean { viewing.touched(); return super.dispatchTouchEvent(event) }
            override fun dispatchKeyEvent(event: KeyEvent): Boolean { viewing.touched(); return super.dispatchKeyEvent(event) }
        }.apply {
            this.player = player
            setShowSubtitleButton(true)
            // There is only ever one title to move in, and the card needs the room.
            setShowPreviousButton(false)
            setShowNextButton(false)
            setShowBuffering(PlayerView.SHOW_BUFFERING_ALWAYS)
            val view = this
            findViewById<DefaultTimeBar>(androidx.media3.ui.R.id.exo_progress).addListener(object : TimeBar.OnScrubListener {
                override fun onScrubStart(bar: TimeBar, position: Long) = onScrubMove(bar, position)
                override fun onScrubMove(bar: TimeBar, position: Long) {
                    val box = Rect().also { (bar as View).getDrawingRect(it); view.offsetDescendantRectToMyCoords(bar, it) }
                    val length = player.contentDuration
                    scrub = if (length <= 0) null else Scrub(position, box.left + (box.width() * position / length).toInt(), view.height - box.top)
                }
                override fun onScrubStop(bar: TimeBar, position: Long, canceled: Boolean) { scrub = null }
            })
            setControllerVisibilityListener(PlayerView.ControllerVisibilityListener { controls = it == View.VISIBLE })
            findViewById<ViewGroup>(androidx.media3.ui.R.id.exo_basic_controls).addView(audio, 0)
            if (isTv) {
                isFocusable = true
                requestFocus()
                // Only a key brings them, so they never cover the card at the end.
                controllerAutoShow = false
            }
        }
    }
    val tracks = viewing.plan?.audioStreams.orEmpty()
    val step = viewing.step
    val card = step.countdown != null && !small
    val skip = step.offer != null && !card && !small
    LaunchedEffect(tracks.size) { audio.visibility = if (tracks.size > 1) View.VISIBLE else View.GONE }
    LaunchedEffect(small) { view.useController = !small }
    DisposableEffect(player) {
        // The screen would otherwise go dark during a film.
        fun follow() {
            view.keepScreenOn = player.playWhenReady && player.playbackState != Player.STATE_IDLE
        }
        val listener = object : Player.Listener { override fun onEvents(player: Player, events: Player.Events) = follow() }
        follow()
        player.addListener(listener)
        onDispose { player.removeListener(listener) }
    }
    // The remote goes to our buttons while the player's own controls are away.
    val target = remember { FocusRequester() }
    if (isTv) LaunchedEffect(card, skip, controls, choosing, viewing.error) {
        if (controls || choosing || viewing.error != null) return@LaunchedEffect
        if (card || skip) target.requestFocus() else view.requestFocus()
    }
    /** Keys our buttons don't use still work the player. */
    fun Modifier.remoteToPlayer(row: Boolean) = if (!isTv) this else onPreviewKeyEvent {
        val across = it.key == Key.DirectionLeft || it.key == Key.DirectionRight
        val ours = it.key == Key.DirectionCenter || it.key == Key.Enter || it.key == Key.NumPadEnter || it.key == Key.Back
        if (ours || row && across) return@onPreviewKeyEvent false
        val direction = across || it.key == Key.DirectionUp || it.key == Key.DirectionDown
        if (direction && it.type == KeyEventType.KeyDown) view.requestFocus()
        view.dispatchKeyEvent(it.nativeKeyEvent)
    }

    Box(Modifier.fillMaxSize().background(Color.Black).then(if (small) Modifier else Modifier.safeDrawingPadding())) {
        AndroidView(factory = { view }, modifier = Modifier.fillMaxSize())
        if (small) return@Box
        if (!isTv) TextButton(leave, Modifier.align(Alignment.TopStart)) { Text("Back") }
        Column(Modifier.align(Alignment.TopCenter).padding(top = 56.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            if (viewing.unsaved) Note("Progress not saved")
            viewing.notice?.let { Note(it) }
        }
        if (viewing.loading) CircularProgressIndicator(Modifier.align(Alignment.Center))
        // Above the player's own time bar.
        val corner = Modifier.align(Alignment.BottomEnd).padding(end = if (isTv) 48.dp else 16.dp, bottom = 112.dp)
        scrub?.let { at -> viewing.plan?.trickplay?.let { Thumbnail(viewing, it, at) } }
        if (skip && scrub == null) Button(viewing::skip, corner.remoteToPlayer(false).focusRequester(target).remoteFocus()) { Text(step.offer.orEmpty()) }
        if (card) Surface(corner.width(300.dp).remoteToPlayer(true), RoundedCornerShape(12.dp), Color(0xeb0b0e14), Color.White) {
            Column(Modifier.padding(horizontal = 14.dp, vertical = 12.dp), Arrangement.spacedBy(6.dp)) {
                Text("Next ${viewing.next}", style = MaterialTheme.typography.labelMedium)
                Text(viewing.nextLine, style = MaterialTheme.typography.titleMedium, maxLines = 2)
                Text(if (step.asking) "Still watching?" else "Starts in ${step.countdown} s")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(viewing::playNow, Modifier.focusRequester(target).remoteFocus()) { Text(if (step.asking) "Keep watching" else "Play now") }
                    TextButton(viewing::cancel, Modifier.remoteFocus()) { Text(if (step.asking) "Stop" else "Cancel") }
                }
            }
        }
        viewing.error?.let {
            Column(Modifier.align(Alignment.Center).background(Color.Black)) {
                Text(it, color = Color.White)
                Button(viewing::retry, Modifier.remoteFocus(true)) { Text("Retry") }
            }
        }
    }
    if (choosing && !small) ChoiceDialog("Audio", audioNames(tracks), tracks.indexOfFirst { it.streamIndex == viewing.heard }, { choosing = false }) {
        choosing = false
        viewing.listen(tracks[it].streamIndex)
    }
}

/** A finger or the remote on the time bar: the time it is at, and where that is, in px from the left and the bottom. */
private class Scrub(val at: Long, val x: Int, val above: Int)

/** The place of the picture for [at] in all of them. A time between two shows the earlier. */
internal fun Thumbnails.tile(at: Long) = (at / intervalMs).toInt().coerceIn(0, count - 1)

/** The picture at the place being scrubbed to, with its time. */
@Composable
private fun Thumbnail(viewing: Viewing, all: Thumbnails, scrub: Scrub) {
    val tile = all.tile(scrub.at)
    val sheet = all.sheets.getOrNull(tile / (all.columns * all.rows)) ?: return
    // Moving on within a sheet neither loads nor unpacks it again.
    val picture by key(sheet) { produceState<ImageBitmap?>(null) {
        try { value = viewing.sheet(sheet)?.let { withContext(Dispatchers.Default) { unpacked(it) } } }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* Scrubbing works without pictures. */ }
    } }
    val shown = picture ?: return
    val place = (tile % (all.columns * all.rows)).let { IntOffset(it % all.columns * all.width, it / all.columns * all.height) }
    val time = clockTime(scrub.at)
    Column(Modifier.layout { measurable, room ->
        val card = measurable.measure(room.copy(minWidth = 0, minHeight = 0))
        layout(room.maxWidth, room.maxHeight) {
            card.place((scrub.x - card.width / 2).coerceIn(0, (room.maxWidth - card.width).coerceAtLeast(0)), room.maxHeight - scrub.above - card.height)
        }
    }.background(Color(0xeb0b0e14), RoundedCornerShape(8.dp)).padding(4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Image(BitmapPainter(shown, place, IntSize(all.width, all.height)), "Picture at $time", Modifier.width(if (isTv) 240.dp else 160.dp).aspectRatio(all.width.toFloat() / all.height))
        Text(time, color = Color.White, style = MaterialTheme.typography.labelMedium)
    }
}

/** A whole sheet at two bytes a pixel, 11 MB: a Fire TV stick has little memory. */
private fun unpacked(sheet: ByteArray) = BitmapFactory.decodeByteArray(sheet, 0, sheet.size,
    BitmapFactory.Options().apply { inPreferredConfig = Bitmap.Config.RGB_565 })?.asImageBitmap()

@Composable
private fun Note(text: String) = Text(text, Modifier.background(Color(0xbf000000)).padding(horizontal = 8.dp, vertical = 4.dp), Color.White)

private fun audioNames(tracks: List<AudioTrack>): List<String> {
    val used = mutableMapOf<String, Int>()
    return tracks.map { track ->
        val language = track.language?.let { Locale.forLanguageTag(it).displayLanguage.ifEmpty { it } } ?: "Unknown language"
        val name = listOfNotNull(language, track.codec?.uppercase()).joinToString(" · ")
        val count = (used[name] ?: 0) + 1
        used[name] = count
        if (count == 1) name else "$name ($count)"
    }
}

/** Leaving the app during playback shrinks the video, on phones that can.
 *  Answers whether it is small now. */
@Composable
internal fun pictureInPicture(player: Player): Boolean {
    val activity = LocalActivity.current as? ComponentActivity
    var small by remember { mutableStateOf(false) }
    if (isTv || activity == null || !activity.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)) return false
    DisposableEffect(activity, player) {
        fun playing() = player.playWhenReady && player.playbackState in listOf(Player.STATE_BUFFERING, Player.STATE_READY)
        fun shape(offer: Boolean) = PictureInPictureParams.Builder().apply {
            val size = player.videoSize
            // Android refuses anything narrower or wider.
            if (size.width > 0 && size.height > 0 && size.width.toFloat() / size.height in 0.42f..2.39f)
                setAspectRatio(Rational(size.width, size.height)) else setAspectRatio(Rational(16, 9))
            if (Build.VERSION.SDK_INT >= 31) setAutoEnterEnabled(offer)
        }.build()
        val listener = object : Player.Listener {
            override fun onEvents(player: Player, events: Player.Events) = activity.setPictureInPictureParams(shape(playing()))
        }
        // Android 12 and later shrink it by themselves.
        val leaving = Runnable { if (Build.VERSION.SDK_INT < 31 && playing()) activity.enterPictureInPictureMode(shape(true)) }
        val changed = Consumer<PictureInPictureModeChangedInfo> { small = it.isInPictureInPictureMode }
        activity.setPictureInPictureParams(shape(playing()))
        player.addListener(listener)
        activity.addOnUserLeaveHintListener(leaving)
        activity.addOnPictureInPictureModeChangedListener(changed)
        onDispose {
            player.removeListener(listener)
            activity.removeOnUserLeaveHintListener(leaving)
            activity.removeOnPictureInPictureModeChangedListener(changed)
            activity.setPictureInPictureParams(shape(false))
        }
    }
    return small
}

@Composable
internal fun AdminStopNotice(exit: () -> Unit) {
    Column(Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding(),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("Playback was stopped by an administrator.", color = Color.White)
        Button(exit, Modifier.remoteFocus(true)) { Text("Done") }
    }
}
