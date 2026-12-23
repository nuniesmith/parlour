package org.parlour.phone

import BookPlayer
import Speaker
import SpeakerEvents
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import android.os.PowerManager
import android.util.Base64
import androidx.annotation.OptIn
import androidx.compose.runtime.*
import androidx.media3.common.*
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.extractor.DefaultExtractorsFactory
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import kotlinx.coroutines.*
import parlour.api.Book
import parlour.api.Episode

/** What is being listened to. It belongs to the app, not to a screen: Android
 *  may take the screen away while a book plays. */
@Stable
internal class Listening(context: Context, open: () -> Player = { narrator(context) }) {
    private val narration = Narration(context, open)
    private val speeds = context.getSharedPreferences("speeds", Context.MODE_PRIVATE)
    private var work = SupervisorJob()

    var player by mutableStateOf<BookPlayer?>(null)
        private set
    /** Where the book came from, with its own sign-in. */
    var api: Connection? = null
        private set
    /** The saved server and the profile that listens. */
    private var server = ""
    private var viewer = ""

    /** [from] null: where it was left. */
    fun play(api: Connection, server: String, viewer: String, book: Book, from: Long?, episode: Episode? = null) {
        if (player?.book?.id != book.id) {
            close()
            this.api = api; this.server = server; this.viewer = viewer
            work = SupervisorJob()
            player = BookPlayer(api.phone, book, api.base, narration, CoroutineScope(Dispatchers.Main + work),
                speeds.getFloat(episode?.podcastId ?: book.id, 1f).toDouble(), episode)
        }
        from?.let { player?.seek(it) }
        player?.play()
    }

    /** Speed is kept per book, and per show, on this device (D35). */
    fun playAt(speed: Double) {
        val player = player ?: return
        player.playAt(speed)
        speeds.edit().putFloat(player.episode?.podcastId ?: player.book.id, speed.toFloat()).apply()
    }

    /** A video takes over: pause, and give up the headset's buttons until Play. */
    fun rest() {
        player?.pause()
        narration.rest()
    }

    fun close() {
        player?.close()
        player = null
        work.complete()
    }

    /** Before the sign-in moves to [viewer]: another profile's book stops, and
     *  its last place is saved while the server still counts it as theirs. */
    suspend fun leave(server: String, viewer: String) {
        if (this.server == server && this.viewer == viewer) return
        close()
        work.join()
    }

    fun forget(server: String) { if (this.server == server) close() }

    companion object {
        private var one: Listening? = null
        fun of(context: Context) = one ?: Listening(context.applicationContext).also { one = it }
    }
}

/** Finds each episode's file once: seeking asks for more of the same one. */
@OptIn(UnstableApi::class)
internal class Whereabouts(private val find: (String) -> String = { episodeFile(it) }) : ResolvingDataSource.Resolver {
    private var found: Pair<String, String>? = null

    @Synchronized override fun resolveDataSpec(spec: DataSpec): DataSpec {
        val asked = spec.uri.toString()
        if (spec.uri.path?.let { "/podcast-episodes/" in it && it.endsWith("/stream") } != true) return spec
        val file = found?.takeIf { it.first == asked }?.second ?: find(asked).also { found = asked to it }
        return spec.withUri(Uri.parse(file))
    }
}

@OptIn(UnstableApi::class)
private fun narrator(context: Context): Player = ExoPlayer.Builder(context)
    // Some MP3s have no table to seek by; without this they only play from the start.
    .setMediaSourceFactory(DefaultMediaSourceFactory(ResolvingDataSource.Factory(DefaultDataSource.Factory(context), Whereabouts()), DefaultExtractorsFactory().setConstantBitrateSeekingEnabled(true)))
    .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_SPEECH).build(), true)
    .setHandleAudioBecomingNoisy(true).setWakeMode(C.WAKE_MODE_NETWORK).build()

/** Plays one file at a time for [BookPlayer], and shows the chapter to
 *  Android: its notification, the lock screen and headset buttons. */
@OptIn(UnstableApi::class)
private class Narration(private val context: Context, private val open: () -> Player) : Speaker, Player.Listener {
    private var player: Player? = null
    private var session: MediaSession? = null
    private var events: SpeakerEvents? = null
    private var back = 30
    private var artwork: ByteArray? = null
    private val controls = Controls()
    private val awake = context.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "parlour:listening")
        .apply { setReferenceCounted(false) }

    /** Time to save the place or open the next file, with no sound to keep the device up. */
    private fun stayAwake() = awake.acquire(30_000)

    override fun listen(events: SpeakerEvents?, back: Int) { this.events = events; this.back = back }

    override fun load(url: String, position: Long, play: Boolean, speed: Double) {
        val player = player ?: open().also { it.addListener(this); player = it }
        player.setMediaItem(MediaItem.fromUri(url), position)
        player.prepare()
        if (play) play(speed) else player.setPlaybackSpeed(speed.toFloat())
    }

    override fun play(speed: Double) {
        val player = player ?: return
        player.setPlaybackSpeed(speed.toFloat())
        if (session == null) session = MediaSession.Builder(context, controls).setId("listening")
            .setSessionActivity(PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE))
            .setMediaButtonPreferences(listOf(
                CommandButton.Builder(if (back == 15) CommandButton.ICON_SKIP_BACK_15 else CommandButton.ICON_SKIP_BACK_30)
                    .setPlayerCommand(Player.COMMAND_SEEK_BACK).setDisplayName("Back $back seconds").setSlots(CommandButton.SLOT_BACK).build(),
                CommandButton.Builder(CommandButton.ICON_SKIP_FORWARD_30)
                    .setPlayerCommand(Player.COMMAND_SEEK_FORWARD).setDisplayName("Forward 30 seconds").setSlots(CommandButton.SLOT_FORWARD).build(),
            )).build()
        ListeningService.show(context, session!!)
        player.play()
    }

    override fun pause() { player?.pause() }
    override fun seek(position: Long) { player?.seekTo(position) }
    override fun place() = player?.currentPosition ?: 0
    override fun length() = player?.duration?.takeIf { it != C.TIME_UNSET } ?: 0

    override fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean) =
        controls.show(title, book, elapsed, length, speed, playing)

    override fun cover(data: String) { artwork = Base64.decode(data, Base64.DEFAULT); controls.invalidate() }

    // Radio has no screens here yet.
    override fun live(url: String) = error("No radio")
    override fun station(name: String, title: String?, playing: Boolean) = error("No radio")

    fun rest() {
        ListeningService.hide(context)
        session?.release()
        session = null
    }

    override fun close() {
        rest()
        player?.release()
        player = null
        artwork = null
    }

    override fun onPlaybackStateChanged(state: Int) {
        if (state != Player.STATE_ENDED) return
        stayAwake()
        events?.ended()
    }

    override fun onPlayerError(error: PlaybackException) {
        stayAwake()
        events?.failed()
    }

    /** Waiting for data still counts as playing; a phone call doesn't. */
    override fun onEvents(player: Player, changes: Player.Events) {
        val playing = player.playWhenReady && player.playbackSuppressionReason == Player.PLAYBACK_SUPPRESSION_REASON_NONE &&
            player.playbackState in listOf(Player.STATE_BUFFERING, Player.STATE_READY)
        if (!playing) stayAwake()
        events?.playing(playing)
    }

    /** The chapter as Android sees it. What it asks for goes through
     *  [BookPlayer], which knows the other files and saves the place. */
    private inner class Controls : SimpleBasePlayer(Looper.getMainLooper()) {
        private var title = ""
        private var book: Book? = null
        private var length = 0L
        private var speed = 1f
        private var playing = false
        private var place = PositionSupplier.ZERO

        fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean) {
            this.title = title; this.book = book; this.length = length; this.speed = speed.toFloat(); this.playing = playing
            place = if (playing) PositionSupplier.getExtrapolating(elapsed, this.speed) else PositionSupplier.getConstant(elapsed)
            invalidateState()
        }

        fun invalidate() = invalidateState()

        override fun getState(): State {
            val state = State.Builder().setAvailableCommands(Player.Commands.Builder()
                .addAll(COMMAND_PLAY_PAUSE, COMMAND_SEEK_BACK, COMMAND_SEEK_FORWARD, COMMAND_GET_CURRENT_MEDIA_ITEM, COMMAND_GET_METADATA, COMMAND_GET_TIMELINE)
                .addIf(COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM, length > 0).build())
            val book = book ?: return state.build()
            val about = MediaMetadata.Builder().setTitle(title).setAlbumTitle(book.title).setArtist(book.authors.joinToString(", "))
                .setMediaType(MediaMetadata.MEDIA_TYPE_AUDIO_BOOK_CHAPTER)
                .apply { artwork?.let { setArtworkData(it, MediaMetadata.PICTURE_TYPE_FRONT_COVER) } }.build()
            return state.setPlaylist(listOf(MediaItemData.Builder(book.id)
                    .setMediaItem(MediaItem.Builder().setMediaId(book.id).setMediaMetadata(about).build())
                    .setIsSeekable(length > 0).setDurationUs(if (length > 0) length * 1000 else C.TIME_UNSET).build()))
                .setPlaybackState(STATE_READY).setPlayWhenReady(playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
                .setPlaybackParameters(PlaybackParameters(speed)).setContentPositionMs(place)
                .setSeekBackIncrementMs(back * 1000L).setSeekForwardIncrementMs(30_000).build()
        }

        override fun handleSetPlayWhenReady(play: Boolean): ListenableFuture<*> {
            stayAwake()
            if (play) events?.remotePlay() else events?.remotePause()
            return Futures.immediateVoidFuture()
        }

        override fun handleSeek(index: Int, position: Long, command: Int): ListenableFuture<*> {
            when (command) {
                COMMAND_SEEK_BACK -> events?.remoteSkip(-back)
                COMMAND_SEEK_FORWARD -> events?.remoteSkip(30)
                else -> events?.remoteSeek(position)
            }
            return Futures.immediateVoidFuture()
        }

        override fun handleRelease(): ListenableFuture<*> = Futures.immediateVoidFuture()
    }
}

/** Keeps the app running, with its notification, while a book plays. */
@OptIn(UnstableApi::class)
class ListeningService : MediaSessionService() {
    override fun onCreate() {
        super.onCreate()
        running = this
        session?.let(::addSession)
    }

    override fun onGetSession(caller: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        if (running === this) running = null
        super.onDestroy()
    }

    companion object {
        private var running: ListeningService? = null
        private var session: MediaSession? = null

        internal fun show(context: Context, session: MediaSession) {
            this.session = session
            val service = running
            if (service != null) service.addSession(session)
            else try { context.startService(Intent(context, ListeningService::class.java)) }
            // Android refuses it from the background. The book plays until Android wants the memory.
            catch (_: IllegalStateException) {}
        }

        internal fun hide(context: Context) {
            session?.let { running?.removeSession(it) }
            session = null
            running = null
            context.stopService(Intent(context, ListeningService::class.java))
        }
    }
}
