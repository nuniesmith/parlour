package org.parlour.phone

import Phone
import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import kotlinx.coroutines.*
import kotlinx.coroutines.selects.select
import parlour.api.TvOrder
import parlour.api.TvPlaying
import kotlin.math.abs

/** Something that plays on this TV, for a phone that is its remote (D190). */
internal interface OnTv {
    fun now(): TvPlaying?
    /** [order]: pause, resume, seek or next. */
    fun take(order: TvOrder)
}

/** What somebody called this TV when they set it up. */
internal fun tvName(context: Context): String = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() }
    ?: if (Build.MANUFACTURER == "Amazon") "Fire TV" else Build.MODEL

/** This TV, for the phones that are its remote. */
internal class TvSet(private val clock: () -> Long = SystemClock::elapsedRealtime) {
    /** The open player, once it is there. */
    var shown: OnTv? = null
    /** The last order it did. One it hasn't done is given again. */
    private var done: String? = null

    /** Tells the server what plays, again as soon as that changes, and does what a phone asks. */
    suspend fun obey(phone: Phone, name: String, now: () -> TvPlaying?, act: suspend (TvOrder) -> Unit) {
        while (true) try {
            val said = now()
            val since = clock()
            val order = coroutineScope {
                val asked = async { phone.listen(name, said, done) }
                val changed = async { while (now().follows(said, clock() - since)) delay(500) }
                select { asked.onAwait { it }; changed.onAwait { null } }.also { asked.cancel(); changed.cancel() }
            }
            // An order meanwhile waits on the server.
            if (order == null) delay(100) else { act(order); done = order.id }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { delay(3_000) /* The network, or a title that is gone. */ }
    }
}

/** Whether it still is what was [said], [ms] later. The server moves the place on by itself. */
private fun TvPlaying?.follows(said: TvPlaying?, ms: Long): Boolean {
    if (this == null || said == null) return this == said
    val expected = said.positionMs + if (said.paused || said.loading) 0 else ms
    return copy(positionMs = 0) == said.copy(positionMs = 0) && abs(positionMs - expected) < 2_000
}
