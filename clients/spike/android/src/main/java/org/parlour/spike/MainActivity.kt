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

class Playback : MediaSessionService() {
    private lateinit var session: MediaSession

    override fun onCreate() {
        super.onCreate()
        val player = ExoPlayer.Builder(this).build()
        player.setMediaItem(MediaItem.Builder()
            .setUri("android.resource://$packageName/${R.raw.sample}")
            .setMediaMetadata(MediaMetadata.Builder().setTitle("North Channel").build())
            .build())
        player.prepare()
        session = MediaSession.Builder(this, player).build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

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
