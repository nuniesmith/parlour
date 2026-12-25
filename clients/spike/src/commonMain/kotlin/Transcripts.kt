import parlour.api.*

/** The passage spoken at [position]: the last timed one that has started.
 *  -1 before the first, and when none is timed. */
internal fun List<Passage>.spokenAt(position: Long) = indexOfLast { it.startMs?.let { start -> start <= position } == true }

/** Which transcript to open: the one asked for, else one in the reader's
 *  language, else the first. Only those the server has fetched. */
internal fun List<Transcript>.pick(wanted: String?, languages: List<String>): Transcript? {
    fun base(tag: String?) = tag.orEmpty().lowercase().split('-', '_').first()
    val ready = filter { it.ready }
    return ready.find { it.id == wanted }
        ?: languages.firstNotNullOfOrNull { language -> ready.find { base(it.language) == base(language) } }
        ?: ready.firstOrNull()
}

/** Who the feed says is in an episode, or makes a show (D161). */
internal val List<Credit>.credited get() = "With " + joinToString(", ") { "${it.name} (${it.role})" }

/** The site a link opens, named beside the publisher's words for it. */
internal val FundingLink.site get() =
    url.substringAfter("://").takeWhile { it !in "/?#" }.substringAfterLast('@').removePrefix("www.")
