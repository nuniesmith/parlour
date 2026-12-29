import parlour.api.Plan
import parlour.api.Segment

/** What the player does and shows where the playhead is now. */
data class Step(
    /** Jump here, with a short [notice]: an automatic skip. */
    val skipTo: Long? = null,
    val notice: String? = null,
    /** The Skip button's words. */
    val offer: String? = null,
    /** Seconds left on the next-episode card; null when it isn't up. */
    val countdown: Int? = null,
    /** The card asks "Still watching?" instead of counting down. */
    val asking: Boolean = false,
    /** Play the next episode, or the film's next part, now. */
    val roll: Boolean = false,
    /** Nothing is left to play or offer: close the player. */
    val end: Boolean = false,
)

/** The player's rules for skipping (D22), the next episode (D23) and
 *  "Still watching?" (D24), the same as the web player's `skip.ts`,
 *  `autoplay.ts` and `stillWatching.ts`. One lasts as long as the open
 *  player; [begin] starts the next episode. Times are in ms. */
class PlayerGuide(plan: Plan) {
    private var plan = plan
    private var segments = plan.playable()
    private val skipped = mutableSetOf<Segment>()
    private var cancelled = false
    private var fired = false
    private var remaining: Long? = null
    private var lastAt = 0L
    private var lastRunning = false
    private var idleRolls = 0

    private val credits get() = segments.firstOrNull { it.kind == "credits" }
    private val autoplay get() = plan.autoplayNext == true && plan.nextEpisode != null && !fired
    private val asking get() = idleRolls >= STILL_WATCHING_AFTER

    /** What follows, in a word. */
    val next: String get() = if (plan.nextPart != null) "part" else if (plan.nextEpisode?.kind == "movie") "film" else "episode"

    /** "Harbour · S1:E3 · Title", or a film's title, or "part 2" of the one that plays (D159). */
    val nextLine: String get() = plan.nextPart?.let { "part ${it.index}" } ?: plan.nextEpisode?.let { next ->
        listOfNotNull(next.seriesTitle, if (next.airedOn == null && (next.seasonNumber == null || next.episodeNumber == null)) next.title else next.named).joinToString(" · ")
    }.orEmpty()

    fun begin(plan: Plan) {
        this.plan = plan
        segments = plan.playable()
        skipped.clear()
        cancelled = false; fired = false; remaining = null; lastRunning = false
    }

    /** Call on every tick, play, pause, seek and end. [now] is a clock that
     *  only goes forward; [ended]: the player played to its end. */
    fun step(now: Long, position: Long, playing: Boolean, ended: Boolean): Step {
        val atEnd = atEnd(position, ended)
        if (autoplay && !cancelled && (atEnd || inCredits(position))) return card(now, playing || atEnd)
        remaining = null
        // The film goes on by itself: no card, and nobody is asked if they are still there.
        if (atEnd) return if (plan.nextPart != null) Step(roll = ended) else Step(end = ended)
        val segment = segmentAt(position) ?: return Step()
        // After Cancel the credits get the button, whatever the mode.
        val mode = if (segment.kind == "credits" && autoplay) "button" else plan.segmentSkip
        if (mode == "off") return Step()
        if (mode == "auto" && segment !in skipped) {
            if (!playing) return Step()
            skipped.add(segment)
            return if (runsToEnd(segment)) Step(end = true)
                else Step(skipTo = segment.endMs, notice = "Skipped the ${segment.kind}")
        }
        return Step(offer = "Skip " + segment.kind.replaceFirstChar { it.uppercase() })
    }

    private fun card(now: Long, running: Boolean): Step {
        val before = remaining
        val left = when {
            before == null || asking -> COUNTDOWN_MS
            lastRunning -> maxOf(0, before - maxOf(0, now - lastAt))
            else -> before
        }
        lastAt = now
        lastRunning = running && !asking
        if (left == 0L) {
            fired = true; remaining = null
            idleRolls++
            return Step(roll = true)
        }
        remaining = left
        return Step(countdown = ((left + 999) / 1000).toInt(), asking = asking)
    }

    /** The Skip button. */
    fun skip(position: Long): Step {
        val segment = segmentAt(position) ?: return Step()
        return if (runsToEnd(segment)) Step(end = true) else Step(skipTo = segment.endMs)
    }

    /** Play now, or Keep watching. False when the card is already gone. */
    fun playNow(): Boolean {
        interaction()
        if (remaining == null) return false
        fired = true; remaining = null
        return true
    }

    /** Cancel, or Stop: no card again for this episode. */
    fun cancel() {
        interaction()
        cancelled = true; remaining = null
    }

    /** Somebody is at the player, so the count of idle rolls starts over. */
    fun interaction() { idleRolls = 0 }

    /** Where this episode's last report puts it: at the end once only
     *  credits that run there are left, so it counts as watched. */
    fun lastPosition(position: Long, ended: Boolean): Long {
        val end = plan.durationMs ?: return position
        val credits = credits
        return if (atEnd(position, ended) || credits != null && position >= credits.startMs && runsToEnd(credits)) end
            else position
    }

    private fun atEnd(position: Long, ended: Boolean) = ended || plan.durationMs?.let { position >= it } == true

    private fun inCredits(position: Long): Boolean {
        val credits = credits ?: return false
        return position >= credits.startMs && (position < credits.endMs || runsToEnd(credits))
    }

    /** Of overlapping segments, the one that started first. */
    private fun segmentAt(position: Long) =
        segments.filter { position >= it.startMs && position < it.endMs }.minByOrNull { it.startMs }

    /** The two ends can differ a little: they are measured by two tools. */
    private fun runsToEnd(segment: Segment) = plan.durationMs?.let { segment.endMs >= it - 1000 } == true
}

private const val COUNTDOWN_MS = 10_000L

/** Episodes the countdown starts with nobody at the player before it asks. */
private const val STILL_WATCHING_AFTER = 3

private fun Plan.playable() = segments.orEmpty().filter { it.endMs > it.startMs }
