package org.parlour.phone

import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaFormat
import android.view.Display.HdrCapabilities
import androidx.media3.common.*
import androidx.media3.exoplayer.LoadControl
import androidx.media3.exoplayer.analytics.PlayerId
import androidx.media3.exoplayer.mediacodec.MediaCodecUtil
import androidx.media3.exoplayer.source.MediaSource.MediaPeriodId
import kotlinx.serialization.json.*
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.MediaCodecInfoBuilder
import org.robolectric.shadows.ShadowDisplay
import org.robolectric.shadows.ShadowMediaCodecList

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

    /** One of the device's decoders. */
    private fun decoder(name: String, type: String, chip: Boolean, vararg levels: Pair<Int, Int>) = ShadowMediaCodecList.addCodec(MediaCodecInfoBuilder.newBuilder()
        .setName(name).setIsHardwareAccelerated(chip).setIsSoftwareOnly(!chip).setCapabilities(MediaCodecInfoBuilder.CodecCapabilitiesBuilder.newBuilder()
            .setMediaFormat(MediaFormat().apply { setString(MediaFormat.KEY_MIME, type) }).setColorFormats(intArrayOf(1))
            .setProfileLevels(levels.map { (p, l) -> CodecProfileLevel().apply { profile = p; level = l } }.toTypedArray()).build()).build())

    @Test fun theServerLearnsWhatTheVideoChipsDecode() {
        ShadowMediaCodecList.reset(); MediaCodecUtil.clearDecoderInfoCache()
        decoder("c2.chip.avc.decoder", "video/avc", true, CodecProfileLevel.AVCProfileHigh to CodecProfileLevel.AVCLevel41)
        decoder("c2.chip.hevc.decoder", "video/hevc", true, CodecProfileLevel.HEVCProfileMain to CodecProfileLevel.HEVCMainTierLevel51,
            CodecProfileLevel.HEVCProfileMain10 to CodecProfileLevel.HEVCMainTierLevel51)
        decoder("c2.android.av1.decoder", "video/av01", false, CodecProfileLevel.AV1ProfileMain10 to CodecProfileLevel.AV1Level51)
        shadowOf(ShadowDisplay.getDefaultDisplay()).setDisplayHdrCapabilities(0, 500f, 200f, 0f, HdrCapabilities.HDR_TYPE_HDR10)
        val (report, size) = capabilities(RuntimeEnvironment.getApplication())
        val caps = report["caps"]!!.jsonObject
        fun names(key: String, of: JsonObject = caps) = of[key]!!.jsonArray.map { it.jsonPrimitive.content }
        assertEquals("AV1 without a chip is too slow for a film", listOf("h264", "hevc"), names("video", caps["hls"]!!.jsonObject))
        assertEquals("conversions may come in HEVC", "true", "${caps["hardware_hevc"]}")
        assertEquals(listOf("hevc"), names("ten_bit"))
        assertEquals(listOf("hdr10"), names("hdr"))
        assertEquals("the largest any of them takes", 3840 to 2160, size)
        assertEquals("3840 × 2160", "${caps["max_width"]} × ${caps["max_height"]}")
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
