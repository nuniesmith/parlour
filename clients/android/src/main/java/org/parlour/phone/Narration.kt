package org.parlour.phone

import BookPlayer
import Keep
import KeptFiles
import MusicPlayer
import Owner
import forget
import owners
import RadioPlayer
import Speaker
import SpeakerEvents
import posterPath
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
import parlour.api.Station
import parlour.api.TvOrder
import parlour.api.TvPlaying

/** What is being listened to. It belongs to the app, not to a screen: Android
 *  may take the screen away while a book plays. One book, station or queue of songs at a time. */
@Stable
internal class Listening(private val context: Context, private val files: KeptFiles? = if (isTv) null else Downloads.of(context), open: () -> Player = { narrator(context) }) : OnTv {
    private val narration = Narration(context, { (files as Downloads).file(it) }, open)
    private val speeds = context.getSharedPreferences("speeds", Context.MODE_PRIVATE)
    private val habits = context.getSharedPreferences("music", Context.MODE_PRIVATE)
    private var work = SupervisorJob()

    var player by mutableStateOf<BookPlayer?>(null)
        private set
    var radio by mutableStateOf<RadioPlayer?>(null)
        private set
    var music by mutableStateOf<MusicPlayer?>(null)
        private set
    /** Where the book, station or music came from, with its own sign-in. */
    var api: Connection? = null
        private set
    /** The downloads of the profile that signed in last. They go on without a screen, as a book does. */
    var keep by mutableStateOf<Keep?>(null)
        private set
    /** The saved server and the profile that listens. */
    private var server = ""
    private var viewer = ""

    /** [from] null: where it was left. */
    fun play(api: Connection, server: String, viewer: String, book: Book, from: Long?, episode: Episode? = null, heard: ((Episode, Long) -> Unit)? = null) {
        if (player?.book?.id != book.id) {
            begin(api, server, viewer)
            player = BookPlayer(api.phone, api.keep?.local(book, episode) ?: book, api.base, narration, CoroutineScope(Dispatchers.Main + work),
                speeds.getFloat(episode?.podcastId ?: book.id, 1f).toDouble(), episode, keep = api.keep, heard = heard)
        }
        from?.let { player?.seek(it) }
        player?.play()
    }

    fun tune(api: Connection, server: String, viewer: String, station: Station) {
        if (radio?.station?.id != station.id) {
            begin(api, server, viewer)
            radio = RadioPlayer(api.phone, station, api.base, narration, CoroutineScope(Dispatchers.Main + work))
        }
        radio?.let { if (!it.playing && !it.tuning) it.play() }
    }

    /** The queue that is open, or a new one in place of whatever else plays. */
    fun songs(api: Connection, server: String, viewer: String): MusicPlayer = music ?: run {
        begin(api, server, viewer)
        MusicPlayer(api.phone, api.base, narration, CoroutineScope(Dispatchers.Main + work), local = { api.keep?.song(it) }, even = habits.getBoolean("even", true))
            .also { music = it }
    }

    /** Whether songs are played equally loud, on this device (D152). */
    fun evenOut() {
        val player = music ?: return
        player.evenOut(!player.even)
        habits.edit().putBoolean("even", player.even).apply()
    }

    private fun begin(api: Connection, server: String, viewer: String) {
        close()
        this.api = api; this.server = server; this.viewer = viewer
        work = SupervisorJob()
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
        radio?.remotePause()
        music?.pause()
        narration.rest()
    }

    override fun now(): TvPlaying? = player?.run {
        TvPlaying(title = book.title, line = if (episode == null) chapter?.title else episode.showTitle, artwork = if (episode == null) posterPath(book.id) else episode.artworkUrl?.removePrefix("/api/v1/"),
            positionMs = position, durationMs = book.durationMs.takeIf { it > 0 }, paused = !playing && !preparing, loading = preparing, problem = error, next = false)
    } ?: radio?.run {
        TvPlaying(title = station.name, line = title, artwork = station.logoUrl?.removePrefix("/api/v1/"), positionMs = 0, paused = !playing && !tuning, loading = tuning, problem = problem, next = false)
    } ?: music?.run { song?.let {
        TvPlaying(title = it.title, line = it.artists.joinToString(", ") { artist -> artist.name }, artwork = posterPath(it.albumId).takeIf { _ -> it.hasCover },
            positionMs = position, durationMs = length.takeIf { it > 0 }, paused = !on, loading = preparing, problem = error, next = queue.after(repeat, ended = false) != null)
    } }

    override fun take(order: TvOrder) {
        when (order.action) {
            "pause" -> { player?.pause(); radio?.remotePause(); music?.pause() }
            "resume" -> { player?.play(); radio?.remotePlay(); music?.let { if (!it.on) it.toggle() } }
            "seek" -> order.positionMs?.let { player?.seek(it); music?.seek(it) }
            "next" -> music?.next()
        }
    }

    fun close() {
        player?.close()
        player = null
        radio?.close()
        radio = null
        music?.close()
        music = null
        work.complete()
    }

    /** Before the sign-in moves to [viewer]: another profile's book stops. Its last
     *  place is saved as theirs, however late it arrives (D173). */
    fun leave(server: String, viewer: String, offline: Boolean = false) {
        // A book opened without the server never sends anything, so it stops too.
        if (this.server == server && this.viewer == viewer && (offline || api?.offline != true)) return
        close()
    }

    /** Gives [api] the downloads of [owner]. */
    fun hold(api: Connection, owner: Owner) {
        val files = files ?: return
        val same = keep?.takeIf { it.owner.folder == owner.folder }
        if (same == null) keep?.close() else same.reach(api.phone, owner, api.base)
        keep = same ?: Keep(api.phone, files, owner, api.base, CoroutineScope(Dispatchers.Main + SupervisorJob()), "android",
            { withContext(Dispatchers.Default) { capabilities(context).first.toString() } })
        api.keep = keep
    }

    /** Everyone with downloads here. */
    fun owners() = files?.owners().orEmpty()

    fun remove(id: String) {
        if (player?.book?.id == id && player?.local == true || music?.playsFrom(id) == true) close()
        keep?.remove(id)
    }

    /** [identity]: the server's, when no other saved address leads to it. Its downloads go too. */
    suspend fun forget(server: String, identity: String?) {
        if (this.server == server) { close(); work.join() }
        if (identity == null) return
        if (keep?.owner?.server == identity) { keep?.close(); keep = null }
        files?.forget(identity)
    }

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

/** Plays one file at a time for [BookPlayer] and one after another for [MusicPlayer], or a station
 *  for [RadioPlayer], and shows the chapter, song or station to
 *  Android: its notification, the lock screen and headset buttons. */
@OptIn(UnstableApi::class)
private class Narration(private val context: Context, private val file: (String) -> java.io.File, private val open: () -> Player) : Speaker, Player.Listener {
    private var player: Player? = null
    private var session: MediaSession? = null
    private var events: SpeakerEvents? = null
    private var back = 30
    private var artwork: ByteArray? = null
    /** A radio station: no place, no speed, and nothing to skip. */
    private var live = false
    private var held = false
    private var share = 1f
    private val stall = Stall { stayAwake(); events?.failed() }
    private val controls = Controls()
    private val awake = context.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "parlour:listening")
        .apply { setReferenceCounted(false) }

    /** Time to save the place, open the next file or tune in again, with no sound to keep the device up. */
    private fun stayAwake() = awake.acquire(if (live) 60_000 else 30_000)

    override fun listen(events: SpeakerEvents?, back: Int) { this.events = events; this.back = back; volume(1.0) }

    override fun volume(share: Double) { this.share = share.toFloat(); player?.volume = this.share }

    override fun load(url: String, position: Long, play: Boolean, speed: Double) {
        val player = opened()
        live = false
        if (back == 0) player.sings()
        player.setMediaItem(item(url), position)
        player.prepare()
        if (play) play(speed) else player.setPlaybackSpeed(speed.toFloat())
    }

    /** Without a scheme, it is a file in the download folder. */
    private fun item(url: String) = MediaItem.fromUri(if ("://" in url) Uri.parse(url) else Uri.fromFile(file(url)))

    override fun next(url: String?): Boolean {
        val player = player ?: return false
        player.removeMediaItems(player.currentMediaItemIndex + 1, player.mediaItemCount)
        if (url != null) player.addMediaItem(item(url))
        return true
    }

    override fun onMediaItemTransition(item: MediaItem?, reason: Int) {
        if (reason != Player.MEDIA_ITEM_TRANSITION_REASON_AUTO) return
        // The next song may still have to load.
        stayAwake()
        player?.let { it.removeMediaItems(0, it.currentMediaItemIndex) }
        events?.moved()
    }

    private fun Player.sings() = setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)

    private fun opened() = player ?: open().also { it.addListener(this); it.volume = share; player = it }

    override fun play(speed: Double) {
        val player = player ?: return
        player.setPlaybackSpeed(speed.toFloat())
        if (session == null) session = MediaSession.Builder(context, controls).setId("listening")
            .setSessionActivity(PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE))
            .setMediaButtonPreferences(if (live || back == 0) emptyList() else listOf(
                CommandButton.Builder(if (back == 15) CommandButton.ICON_SKIP_BACK_15 else CommandButton.ICON_SKIP_BACK_30)
                    .setPlayerCommand(Player.COMMAND_SEEK_BACK).setDisplayName("Back $back seconds").setSlots(CommandButton.SLOT_BACK).build(),
                CommandButton.Builder(CommandButton.ICON_SKIP_FORWARD_30)
                    .setPlayerCommand(Player.COMMAND_SEEK_FORWARD).setDisplayName("Forward 30 seconds").setSlots(CommandButton.SLOT_FORWARD).build(),
            )).build()
        ListeningService.show(context, session!!)
        player.play()
    }

    override fun pause() {
        player?.pause()
        // Even paused, a live stream keeps being asked for and holds the tuner.
        if (live) player?.stop()
    }
    override fun seek(position: Long) { player?.seekTo(position) }
    override fun place() = player?.currentPosition ?: 0
    override fun length() = player?.duration?.takeIf { it != C.TIME_UNSET } ?: 0

    override fun show(title: String, book: Book, elapsed: Long, length: Long, speed: Double, playing: Boolean) =
        controls.show(book.id, MediaMetadata.Builder().setTitle(title).setAlbumTitle(book.title).setArtist(book.authors.joinToString(", "))
            .setMediaType(MediaMetadata.MEDIA_TYPE_AUDIO_BOOK_CHAPTER), elapsed, length, speed, playing)

    override fun cover(data: String?) { artwork = data?.let { Base64.decode(it, Base64.DEFAULT) }; controls.invalidate() }

    override fun song(title: String, artist: String, album: String, elapsed: Long, length: Long, playing: Boolean) =
        controls.show("song", MediaMetadata.Builder().setTitle(title).setAlbumTitle(album).setArtist(artist)
            .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC), elapsed, length, 1.0, playing)

    override fun live(url: String) {
        val player = opened()
        live = true
        held = false
        player.sings()
        player.setMediaItem(liveItem(url))
        player.prepare()
        play(1.0)
    }

    override fun station(name: String, title: String?, playing: Boolean) = controls.station(name, title, playing)

    fun rest() {
        ListeningService.hide(context)
        session?.release()
        session = null
    }

    override fun close() {
        rest()
        stall.stop()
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
        if (live && player?.rejoin(error) == true) return
        stayAwake()
        events?.failed()
    }

    /** Waiting for data still counts as playing; a phone call doesn't. */
    override fun onEvents(player: Player, changes: Player.Events) {
        val silent = player.playbackSuppressionReason != Player.PLAYBACK_SUPPRESSION_REASON_NONE
        if (live) {
            stall.follow(player)
            // After a call the station goes on from now, not from where it was.
            if (held && !silent && player.playWhenReady) player.seekToDefaultPosition()
            held = silent
        }
        // Stopping a station for a call would keep it from coming back by itself.
        val playing = player.playWhenReady && (live || !silent) &&
            player.playbackState in listOf(Player.STATE_BUFFERING, Player.STATE_READY)
        if (!playing) stayAwake()
        events?.playing(playing)
    }

    /** The chapter or song as Android sees it. What it asks for goes through
     *  [BookPlayer], which knows the other files and saves the place, or [MusicPlayer]. */
    private inner class Controls : SimpleBasePlayer(Looper.getMainLooper()) {
        private var id = ""
        private var about: MediaMetadata.Builder? = null
        private var length = 0L
        private var speed = 1f
        private var playing = false
        private var place = PositionSupplier.ZERO
        private var station: MediaMetadata.Builder? = null

        fun station(name: String, title: String?, playing: Boolean) {
            station = MediaMetadata.Builder().setTitle(title ?: name).setArtist(name.takeIf { title != null }).setStation(name).setMediaType(MediaMetadata.MEDIA_TYPE_RADIO_STATION)
            this.playing = playing
            invalidateState()
        }

        fun show(id: String, about: MediaMetadata.Builder, elapsed: Long, length: Long, speed: Double, playing: Boolean) {
            station = null
            this.id = id; this.about = about; this.length = length; this.speed = speed.toFloat(); this.playing = playing
            place = if (playing) PositionSupplier.getExtrapolating(elapsed, this.speed) else PositionSupplier.getConstant(elapsed)
            invalidateState()
        }

        fun invalidate() = invalidateState()

        private fun MediaMetadata.Builder.pictured() = apply { artwork?.let { setArtworkData(it, MediaMetadata.PICTURE_TYPE_FRONT_COVER) } }.build()

        override fun getState(): State {
            station?.let { about -> return State.Builder().setAvailableCommands(Player.Commands.Builder()
                    .addAll(COMMAND_PLAY_PAUSE, COMMAND_GET_CURRENT_MEDIA_ITEM, COMMAND_GET_METADATA, COMMAND_GET_TIMELINE).build())
                .setPlaylist(listOf(MediaItemData.Builder("station").setMediaItem(MediaItem.Builder().setMediaId("station").setMediaMetadata(about.pictured()).build()).setIsDynamic(true).build()))
                .setPlaybackState(STATE_READY).setPlayWhenReady(playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST).build() }
            val state = State.Builder().setAvailableCommands(Player.Commands.Builder()
                .addAll(COMMAND_PLAY_PAUSE, COMMAND_GET_CURRENT_MEDIA_ITEM, COMMAND_GET_METADATA, COMMAND_GET_TIMELINE)
                .run { if (back == 0) addAll(COMMAND_SEEK_TO_PREVIOUS, COMMAND_SEEK_TO_NEXT) else addAll(COMMAND_SEEK_BACK, COMMAND_SEEK_FORWARD) }
                .addIf(COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM, length > 0).build())
            val about = about?.pictured() ?: return state.build()
            return state.setPlaylist(listOf(MediaItemData.Builder(id)
                    .setMediaItem(MediaItem.Builder().setMediaId(id).setMediaMetadata(about).build())
                    .setIsSeekable(length > 0).setDurationUs(if (length > 0) length * 1000 else C.TIME_UNSET).build()))
                .setPlaybackState(STATE_READY).setPlayWhenReady(playing, PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
                .setPlaybackParameters(PlaybackParameters(speed)).setContentPositionMs(place)
                .apply { if (back > 0) setSeekBackIncrementMs(back * 1000L).setSeekForwardIncrementMs(30_000) }.build()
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
                COMMAND_SEEK_TO_PREVIOUS -> events?.remotePrevious()
                COMMAND_SEEK_TO_NEXT -> events?.remoteNext()
                else -> events?.remoteSeek(position)
            }
            return Futures.immediateVoidFuture()
        }

        override fun handleRelease(): ListenableFuture<*> = Futures.immediateVoidFuture()
    }
}

/** Keeps the app running, with its notification, while a book, station or song plays. */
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
