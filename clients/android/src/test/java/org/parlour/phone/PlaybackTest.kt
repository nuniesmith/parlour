package org.parlour.phone

import androidx.media3.common.*
import androidx.media3.exoplayer.LoadControl
import androidx.media3.exoplayer.analytics.PlayerId
import androidx.media3.exoplayer.source.MediaSource.MediaPeriodId
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class PlaybackTest {
    @Test fun cellularRoundTripKeepsDecoderLimits() {
        val wifi = TrackSelectionParameters.DEFAULT.phoneLimits(1280 to 720, false)
        val mobile = wifi.phoneLimits(null, true)
        assertEquals(4_000_000, mobile.maxVideoBitrate)
        assertEquals(1280, mobile.maxVideoWidth)
        assertEquals(720, mobile.maxVideoHeight)
        assertEquals(Int.MAX_VALUE, wifi.maxVideoBitrate)
        assertEquals(wifi, mobile.phoneLimits(null, false))
    }

    @Test fun startupAndRefillUseDifferentThresholds() {
        val buffer = phoneBuffer()
        fun at(ms: Long, stalled: Boolean = false) = LoadControl.Parameters(
            PlayerId.UNSET, Timeline.EMPTY, MediaPeriodId("film"), 0, ms * 1000, 1f,
            true, stalled, C.TIME_UNSET, C.TIME_UNSET)
        assertFalse(buffer.shouldStartPlayback(at(2499)))
        assertTrue(buffer.shouldStartPlayback(at(2500)))
        assertFalse(buffer.shouldStartPlayback(at(4999, true)))
        assertTrue(buffer.shouldStartPlayback(at(5000, true)))
        buffer.onPrepared(PlayerId.UNSET)
        assertTrue(buffer.shouldContinueLoading(at(49_999)))
        assertTrue(buffer.shouldContinueLoading(at(119_999)))
        assertFalse(buffer.shouldContinueLoading(at(120_000)))
        assertFalse(buffer.shouldContinueLoading(at(50_000)))
        assertTrue(buffer.shouldContinueLoading(at(49_999)))
        buffer.onReleased(PlayerId.UNSET)
    }
}
