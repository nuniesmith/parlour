package org.parlour.phone

import StoppedByAdmin
import android.media.MediaCodecList
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.media3.common.*
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.ui.PlayerView
import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import parlour.api.Plan
import parlour.api.Started
import parlour.api.Video
import java.io.IOException

private fun capabilities(): Pair<JsonObject, Pair<Int, Int>?> {
    val decoders = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filterNot { it.isEncoder }
    val types = decoders.flatMap { it.supportedTypes.toList() }
    val video = mapOf("video/avc" to "h264", "video/hevc" to "hevc", "video/x-vnd.on2.vp9" to "vp9",
        "video/av01" to "av1").filterKeys { it in types }.values.toList()
    val audio = mapOf("audio/mp4a-latm" to "aac", "audio/ac3" to "ac3", "audio/eac3" to "eac3",
        "audio/opus" to "opus", "audio/mpeg" to "mp3", "audio/flac" to "flac").filterKeys { it in types }.values.toList()
    val avc = decoders.filter { "video/avc" in it.supportedTypes }
        .mapNotNull { it.getCapabilitiesForType("video/avc").videoCapabilities }
    val size = listOf(7680 to 4320, 3840 to 2160, 1920 to 1080, 1280 to 720, 854 to 480)
        .firstOrNull { (w, h) -> avc.any { it.isSizeSupported(w, h) } }
    fun codecs(container: String? = null) = buildJsonObject {
        container?.let { put("container", it) }
        put("video", wire.encodeToJsonElement(video)); put("audio", wire.encodeToJsonElement(audio))
    }
    return buildJsonObject {
        putJsonObject("caps") {
            putJsonArray("direct") { add(codecs("mp4")); add(codecs("matroska")) }
            put("hls", codecs())
            size?.let { put("max_width", it.first); put("max_height", it.second) }
        }
    } to size
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
internal fun phoneBuffer() = DefaultLoadControl.Builder()
    .setBufferDurationsMs(50_000, 120_000, 2_500, 5_000)
    .setPrioritizeTimeOverSizeThresholds(true).build()

internal fun TrackSelectionParameters.phoneLimits(size: Pair<Int, Int>?, cellular: Boolean) =
    buildUpon().apply {
        size?.let { setMaxVideoSize(it.first, it.second) }
        setMaxVideoBitrate(if (cellular) 4_000_000 else Int.MAX_VALUE)
    }.build()

private fun Plan.media(base: String): MediaItem {
    fun source(path: String): Uri {
        require(path.startsWith("/api/v1/"))
        return Uri.parse(base + path)
    }
    val captions = subtitles.mapNotNull { caption ->
        val url = caption.url ?: return@mapNotNull null
        MediaItem.SubtitleConfiguration.Builder(source(url)).setMimeType(MimeTypes.TEXT_VTT)
            .setLanguage(caption.language).setLabel(caption.title ?: caption.language)
            .setSelectionFlags(if (caption.id == defaultSubtitleId) C.SELECTION_FLAG_DEFAULT else 0).build()
    }
    return MediaItem.Builder().setUri(source(streamUrl)).setSubtitleConfigurations(captions)
        .apply { if (streamKind == "hls") setMimeType(MimeTypes.APPLICATION_M3U8) }.build()
}

private fun Plan.report(position: Long, session: String?) = buildJsonObject {
    put("item_id", itemId); put("file_id", fileId); put("position_ms", position)
    durationMs?.let { put("duration_ms", it) }
    transcodeId?.let { put("transcode_id", it) }
    if (session == null) put("client_name", "Parlour Android") else put("session_id", session)
}

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@Composable
fun Watch(accounts: Accounts, server: String, video: Video, exit: () -> Unit) {
    val context = LocalContext.current
    val player = remember {
        val buffer = if (isTv) DefaultLoadControl.Builder()
            .setTargetBufferBytes(32 * 1024 * 1024)
            .setBufferDurationsMs(15_000, 45_000, 2_500, 5_000).build() else phoneBuffer()
        ExoPlayer.Builder(context).setLoadControl(buffer).build()
    }
    val connectivity = remember { context.getSystemService(ConnectivityManager::class.java)!! }
    fun cellular() = connectivity.getNetworkCapabilities(connectivity.activeNetwork)
        ?.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) == true
    var failed by remember { mutableStateOf(emptySet<String>()) }
    var attempt by remember { mutableIntStateOf(0) }
    var position by remember { mutableStateOf<Long?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(true) }
    var current by remember { mutableStateOf<String?>(null) }
    var reportingError by remember { mutableStateOf(false) }
    var adminStop by remember { mutableStateOf(false) }
    val mediaError = remember(attempt) { CompletableDeferred<PlaybackException>() }

    fun recover() {
        val address = current
        if (address != null && address !in failed) {
            failed = failed + address
            attempt++
        } else error = "Playback stopped. Check your connection or choose another title."
    }
    LifecycleStartEffect(player) { onStopOrDispose { player.pause() } }
    val pendingError by rememberUpdatedState(mediaError)
    DisposableEffect(player) {
        val network = object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                if (!player.isReleased) player.trackSelectionParameters = player.trackSelectionParameters
                    .phoneLimits(null, caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR))
            }
        }
        connectivity.registerDefaultNetworkCallback(network, Handler(Looper.getMainLooper()))
        val listener = object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                loading = state == Player.STATE_BUFFERING
                if (state == Player.STATE_ENDED) exit()
            }
            override fun onPlayerError(e: PlaybackException) {
                position = player.currentPosition
                pendingError.complete(e)
            }
        }
        player.addListener(listener)
        onDispose {
            connectivity.unregisterNetworkCallback(network)
            position = player.currentPosition
            player.removeListener(listener)
            player.release()
        }
    }
    LaunchedEffect(attempt) {
        loading = true
        current = null
        try {
            val api = accounts.connect(server, failed)
            current = api.base
            val (caps, size) = withContext(Dispatchers.Default) { capabilities() }
            val plan = api.read<Plan>("items/${video.id}/playback-info?client=android", caps)
            val start = position ?: plan.resumePositionMs
            val media = plan.media(api.base)
            val session = api.read<Started>("playback/start", plan.report(start, null)).sessionId
            try {
                player.trackSelectionParameters = player.trackSelectionParameters.phoneLimits(size, cellular())
                player.setMediaItem(media, start)
                player.prepare()
                player.play()
                while (true) {
                    // A revoked stream can fail before the heartbeat. Ask the
                    // original session before ending it or switching origins.
                    val failure = withTimeoutOrNull(10_000) { mediaError.await() }
                    try {
                        api.bytes("playback/progress", plan.report(player.currentPosition, session))
                        reportingError = false
                    } catch (_: IOException) { reportingError = true }
                    catch (stop: StoppedByAdmin) {
                        adminStop = true
                        player.stop()
                        reportingError = false
                        return@LaunchedEffect
                    }
                    if (failure != null) {
                        if (failure.errorCode in listOf(PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
                                PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
                                PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS)) recover()
                        else error = "Cannot play this stream (${failure.errorCodeName})."
                        break
                    }
                }
            } finally {
                val last = if (player.isReleased) position ?: start else player.currentPosition
                if (!adminStop) withContext(NonCancellable) {
                    try { api.bytes("playback/stopped", plan.report(last, session)) }
                    catch (_: IOException) { reportingError = true }
                    catch (_: HttpFailure) { reportingError = true }
                }
            }
        } catch (e: CancellationException) { throw e }
        catch (_: IOException) { recover() }
        catch (e: Exception) { player.pause(); error = message(e) }
    }
    if (adminStop) {
        AdminStopNotice(exit)
        return
    }
    Box(Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding()) {
        AndroidView(factory = { PlayerView(it).apply {
            this.player = player
            setShowSubtitleButton(true)
            setShowBuffering(PlayerView.SHOW_BUFFERING_ALWAYS)
            if (isTv) { isFocusable = true; requestFocus() }
        } }, modifier = Modifier.fillMaxSize())
        if (!isTv) TextButton(exit, Modifier.align(Alignment.TopStart)) { Text("Back") }
        if (reportingError) Text("Progress not saved", Modifier.align(Alignment.TopCenter))
        if (loading && error == null) CircularProgressIndicator(Modifier.align(Alignment.Center))
        error?.let {
            Column(Modifier.align(Alignment.Center).background(Color.Black)) {
                Text(it)
                Button({ error = null; failed = emptySet(); attempt++ }, Modifier.remoteFocus(true)) { Text("Retry") }
            }
        }
    }
}

@Composable
internal fun AdminStopNotice(exit: () -> Unit) {
    Column(Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding(),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text("Playback was stopped by an administrator.", color = Color.White)
        Button(exit, Modifier.remoteFocus(true)) { Text("Done") }
    }
}
