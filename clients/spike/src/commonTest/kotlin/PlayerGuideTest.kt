import parlour.api.*
import kotlin.test.*

class PlayerGuideTest {
    private val next = Video(id = "n", title = "Low Tide", kind = "episode", seasonNumber = 1, episodeNumber = 2)
    private fun plan(vararg segments: Segment, skip: String = "button", next: Video? = null, autoplay: Boolean = true) =
        Plan(itemId = "v", fileId = "f", streamUrl = "/api/v1/v", streamKind = "hls", resumePositionMs = 0,
            subtitles = emptyList(), durationMs = 100_000, segments = segments.toList(), segmentSkip = skip,
            nextEpisode = next, autoplayNext = autoplay)
    private fun video(id: String) = Video(id = id, title = id, kind = "movie")
    private val recap = Segment("recap", 0, 8_000)
    private val intro = Segment("intro", 5_000, 20_000)
    private val credits = Segment("credits", 80_000, 90_000)
    private val lastCredits = Segment("credits", 80_000, 99_200)
    private fun PlayerGuide.at(ms: Long, now: Long = 0, playing: Boolean = true, ended: Boolean = false) = step(now, ms, playing, ended)

    @Test fun buttonFollowsTheSegmentThatStartedFirst() {
        val guide = PlayerGuide(plan(intro, recap))
        assertEquals("Skip Recap", guide.at(6_000).offer)
        assertEquals(8_000, guide.skip(6_000).skipTo)
        assertEquals("Skip Intro", guide.at(8_000).offer)
        assertEquals(Step(), guide.at(20_000), "a segment's end is outside it")
        assertEquals(Step(), PlayerGuide(plan(intro, skip = "off")).at(6_000))
    }

    @Test fun autoSkipsOnceAndOnlyWhilePlaying() {
        val guide = PlayerGuide(plan(intro, skip = "auto"))
        assertEquals(Step(), guide.at(6_000, playing = false))
        assertEquals(Step(skipTo = 20_000, notice = "Skipped the intro"), guide.at(6_000))
        assertEquals("Skip Intro", guide.at(6_000).offer, "going back plays it")
    }

    @Test fun skippingCreditsThatRunToTheEndClosesThePlayer() {
        assertTrue(PlayerGuide(plan(lastCredits)).skip(85_000).end)
        assertTrue(PlayerGuide(plan(lastCredits, skip = "auto")).at(85_000).end)
        assertEquals(90_000, PlayerGuide(plan(credits)).skip(85_000).skipTo)
        val guide = PlayerGuide(plan(lastCredits))
        assertEquals(100_000, guide.lastPosition(85_000, false))
        assertEquals(79_000, guide.lastPosition(79_000, false))
        assertEquals(85_000, PlayerGuide(plan(credits)).lastPosition(85_000, false))
    }

    @Test fun theCardCountsOnlyWhilePlayingAndStartsOverAfterSeekingOut() {
        val guide = PlayerGuide(plan(credits, skip = "auto", next = next))
        assertEquals("S1:E2 · Low Tide", guide.nextLine)
        assertEquals("S1:E2–3 · Low Tide", PlayerGuide(plan(credits, next = next.copy(episodeNumberEnd = 3))).nextLine)
        assertEquals(Step(countdown = 10), guide.at(80_000, now = 1_000))
        assertEquals(6, guide.at(84_000, now = 5_000, playing = false).countdown)
        assertEquals(6, guide.at(84_000, now = 60_000).countdown, "paused time doesn't count")
        assertEquals(Step(), guide.at(40_000, now = 61_000))
        assertEquals(10, guide.at(80_000, now = 62_000).countdown)
        assertFalse(guide.at(89_000, now = 71_999).roll)
        assertTrue(guide.at(89_001, now = 72_000).roll)
        assertFalse(guide.playNow(), "it fires once")
    }

    @Test fun theCardAlsoFollowsTheEndOfAnEpisodeWithNoCredits() {
        val guide = PlayerGuide(plan(next = next))
        assertEquals(Step(), guide.at(99_000))
        assertEquals(10, guide.at(100_000, playing = false, ended = true).countdown)
        assertTrue(guide.at(100_000, now = 10_000, playing = false, ended = true).roll)
        assertTrue(PlayerGuide(plan(next = next, autoplay = false)).at(100_000, ended = true).end)
        assertTrue(PlayerGuide(plan()).at(100_000, ended = true).end)
    }

    @Test fun aFilmGoesOnToItsNextPartAtTheVeryEndWithoutACard() {
        val first = plan().copy(part = PlanPart(1, 5), nextPart = NextPart("f2", 2))
        val guide = PlayerGuide(first)
        assertEquals("part 2", guide.nextLine)
        assertEquals(Step(), guide.at(99_999))
        assertEquals(Step(), guide.at(100_000), "the last pictures still play")
        // Also with autoplay off, and however many parts nobody touched it for.
        repeat(4) {
            assertEquals(Step(roll = true), guide.at(100_000, playing = false, ended = true))
            guide.begin(first.copy(autoplayNext = false))
        }
        guide.begin(plan(next = next).copy(part = PlanPart(5, 5)))
        assertEquals(Step(countdown = 10), guide.at(100_000, ended = true), "nobody is asked if they are still there")
    }

    /** D189 */
    @Test fun aPlaylistSaysWhatFollowsWhateverTheServerAndTheProfileSay() {
        val film = Video(id = "a", title = "Paper Moons", kind = "movie")
        val episode = next.copy(id = "b", seriesTitle = "Night Desk")
        val alone = plan(next = next, autoplay = false)
        val list = listOf(film, video("v"), episode)
        val guide = PlayerGuide(alone.within(list))
        assertEquals("episode Night Desk · S1:E2 · Low Tide", "${guide.next} ${guide.nextLine}")
        assertEquals(Step(countdown = 10), guide.at(100_000, ended = true))
        guide.begin(alone.within(list.reversed()))
        assertEquals("film Paper Moons", "${guide.next} ${guide.nextLine}")
        assertTrue(PlayerGuide(alone.copy(autoplayNext = true).within(list.take(2))).at(100_000, ended = true).end, "after its last title nothing follows")
        assertEquals(alone, alone.within(listOf(film)), "it was taken out of the list")
        val part = alone.copy(nextPart = NextPart("f2", 2))
        val parts = PlayerGuide(part.within(list))
        assertEquals("part part 2", "${parts.next} ${parts.nextLine}")
        assertEquals(Step(roll = true), parts.at(100_000, ended = true), "a film goes on by itself, without a card")
    }

    @Test fun cancelKeepsTheCardAwayAndOffersTheButtonInAnyMode() {
        for (mode in listOf("off", "auto", "button")) {
            val guide = PlayerGuide(plan(credits, skip = mode, next = next))
            guide.at(80_000)
            guide.cancel()
            assertEquals(Step(offer = "Skip Credits"), guide.at(81_000))
            assertTrue(guide.at(100_000, ended = true).end)
        }
    }

    @Test fun asksAfterThreeRollsNobodyWasThereFor() {
        val guide = PlayerGuide(plan(next = next))
        fun roll() {
            guide.at(100_000, now = 0, ended = true)
            assertTrue(guide.at(100_000, now = 10_000, ended = true).roll)
            guide.begin(plan(next = next))
        }
        repeat(3) { roll() }
        assertTrue(guide.at(100_000, now = 0, ended = true).asking)
        assertEquals(Step(countdown = 10, asking = true), guide.at(100_000, now = 999_000, ended = true))
        guide.interaction()
        assertEquals(Step(countdown = 10), guide.at(100_000, now = 999_100, ended = true))
        assertTrue(guide.playNow())
        guide.begin(plan(next = next))
        repeat(2) { roll() }
        assertFalse(guide.at(100_000, now = 0, ended = true).asking, "Play now started the count over")
    }
}
