package org.parlour.spike

import Audio
import Parlour
import android.content.ComponentName
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.core.content.ContextCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.*
import com.google.common.util.concurrent.Futures

class Playback : MediaLibraryService() {
    private lateinit var session: MediaLibrarySession
    private val root = MediaItem.Builder().setMediaId("books")
        .setMediaMetadata(MediaMetadata.Builder().setTitle("Audiobooks")
            .setIsBrowsable(true).setIsPlayable(false).build()).build()
    private val sample by lazy {
        MediaItem.Builder().setMediaId("north-channel")
            .setUri("android.resource://$packageName/${R.raw.sample}")
            .setMediaMetadata(MediaMetadata.Builder().setTitle("North Channel")
                .setArtist("M. Reid").setIsBrowsable(false).setIsPlayable(true).build()).build()
    }

    override fun onCreate() {
        super.onCreate()
        val player = ExoPlayer.Builder(this).build()
        player.setMediaItem(sample)
        player.prepare()
        session = MediaLibrarySession.Builder(this, player, object : MediaLibrarySession.Callback {
            override fun onGetLibraryRoot(session: MediaLibrarySession, browser: MediaSession.ControllerInfo,
                params: LibraryParams?) = Futures.immediateFuture(LibraryResult.ofItem(root, params))

            override fun onGetChildren(session: MediaLibrarySession, browser: MediaSession.ControllerInfo,
                parentId: String, page: Int, pageSize: Int, params: LibraryParams?) =
                Futures.immediateFuture(LibraryResult.ofItemList(
                    if (parentId == root.mediaId && page == 0) listOf(sample) else emptyList(), params))

            override fun onGetItem(session: MediaLibrarySession, browser: MediaSession.ControllerInfo, mediaId: String) =
                Futures.immediateFuture(when (mediaId) {
                    root.mediaId -> LibraryResult.ofItem(root, null)
                    sample.mediaId -> LibraryResult.ofItem(sample, null)
                    else -> LibraryResult.ofError<MediaItem>(SessionError.ERROR_BAD_VALUE)
                })

            override fun onAddMediaItems(mediaSession: MediaSession, controller: MediaSession.ControllerInfo,
                mediaItems: List<MediaItem>) = Futures.immediateFuture(
                    mediaItems.filter { it.mediaId == sample.mediaId }.map { sample })
        }).build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) =
        session.takeIf { controllerInfo.uid == applicationInfo.uid || controllerInfo.isTrusted }

    override fun onDestroy() {
        session.player.release()
        session.release()
        super.onDestroy()
    }
}

class MainActivity : ComponentActivity() {
    private val controller by lazy {
        MediaController.Builder(this, SessionToken(this, ComponentName(this, Playback::class.java))).buildAsync()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        controller.addListener({
            if (isDestroyed || controller.isCancelled) return@addListener
            val player = controller.get()
            val audio = object : Audio {
                override fun playing() = player.isPlaying
                override fun position() = player.currentPosition / 1000.0
                override fun play() {
                    if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
                    player.play()
                }
                override fun pause() = player.pause()
                override fun seek(seconds: Double) = player.seekTo((seconds * 1000).toLong())
            }
            setContent { Parlour(audio) }
        }, ContextCompat.getMainExecutor(this))
    }

    override fun onDestroy() {
        MediaController.releaseFuture(controller)
        super.onDestroy()
    }
}
