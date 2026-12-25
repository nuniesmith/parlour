import parlour.api.*

/** The episode as [BookPlayer] plays it: a book of one file. */
internal fun Episode.asBook(chapters: List<Chapter> = emptyList()): Book {
    val length = lengthMs ?: 0
    return Book(id, title, listOf(showTitle), length, hasCover = artworkUrl != null, progress = progress,
        tracks = listOf(Track(0, streamUrl, TrackPlan(if (delivery == "aac") "Transcode" else "DirectPlay"))),
        chapters = chapters.endingAt(length))
}

/** The server gives an episode's chapters no end: each ends where the next starts. */
internal fun List<EpisodeChapter>.asChapters() = map { Chapter(it.title, it.startMs, it.startMs) }

internal fun List<Chapter>.endingAt(length: Long) =
    mapIndexed { i, chapter -> chapter.copy(endMs = getOrNull(i + 1)?.startMs ?: maxOf(length, chapter.startMs)) }

private val MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ")

/** "5 Mar 2024", from "2024-03-05" and whatever follows it. */
internal fun shortDate(from: String) = from.take(10).split("-").mapNotNull { it.toIntOrNull() }
    .takeIf { it.size == 3 && it[1] in 1..12 }?.let { "${it[2]} ${MONTHS[it[1] - 1]} ${it[0]}" }

/** "27 Nov 2026 · 59 min · S2 · E5 · Bonus", with only what is known. */
internal val Episode.facts: String get() {
    val date = publishedAt?.let(::shortDate)
    val length = lengthMs?.let { length ->
        if (!progress.finished && progress.positionMs > 0) spokenLength(length - progress.positionMs) + " left" else spokenLength(length)
    }
    return listOfNotNull(date, length, "Played".takeIf { progress.finished }, season?.let { "S$it" }, episodeNumber?.let { "E$it" },
        episodeType?.takeIf { it == "trailer" || it == "bonus" }?.replaceFirstChar { it.uppercase() }).joinToString(" · ")
}

/** "12 episodes · 1 in progress · 3 played" */
internal val Show.counts: String get() {
    val all = episodeCount ?: 0
    return listOfNotNull(if (all == 1) "1 episode" else "$all episodes",
        inProgressCount?.takeIf { it > 0 }?.let { "$it in progress" },
        finishedCount?.takeIf { it > 0 }?.let { "$it played" }).joinToString(" · ")
}

/** A piece of a feed's notes: text, and where it links to. */
internal data class Note(val text: String, val link: String? = null)

private val HREF = Regex("""(?:^|\s)href\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))""", RegexOption.IGNORE_CASE)
private val ENTITY = Regex("&(#[0-9]{1,7}|#[xX][0-9a-fA-F]{1,6}|[a-zA-Z]+);")
private val ENTITIES = mapOf("amp" to "&", "lt" to "<", "gt" to ">", "quot" to "\"", "apos" to "'", "nbsp" to " ", "hellip" to "…",
    "ndash" to "–", "mdash" to "—", "lsquo" to "‘", "rsquo" to "’", "ldquo" to "“", "rdquo" to "”", "bull" to "•", "copy" to "©")
private val BLOCKS = setOf("p", "div", "ul", "ol", "blockquote", "pre", "h1", "h2", "h3", "h4", "h5", "h6")
/** Dropped with everything inside them. */
private val DROPPED = setOf("script", "style", "iframe", "object", "svg", "head", "template", "noscript")

private const val LONGEST_TAG = 5000

/** Where the tag or comment at [start] ends, or -1 when it isn't one. By
 *  hand and bounded: a pattern can overflow the stack on a broken feed. */
private fun tagEnd(text: String, start: Int): Int {
    if (text.startsWith("<!--", start)) return text.indexOf("-->", start + 4).let { if (it < 0) -1 else it + 3 }
    val name = if (text.getOrNull(start + 1) == '/') start + 2 else start + 1
    if (text.getOrNull(name)?.let { it in 'a'..'z' || it in 'A'..'Z' } != true) return -1
    var quote: Char? = null
    for (i in name until minOf(text.length, start + LONGEST_TAG)) {
        val char = text[i]
        if (quote != null) { if (char == quote) quote = null }
        else if (char == '>') return i + 1
        else if (char == '"' || char == '\'') quote = char
    }
    return -1
}

private fun decoded(text: String) = ENTITY.replace(text) { found ->
    val name = found.groupValues[1]
    if (name[0] != '#') return@replace ENTITIES[name] ?: found.value
    val code = if (name[1] in "xX") name.drop(2).toInt(16) else name.drop(1).toInt()
    when (code) {
        in 0xD800..0xDFFF, 0 -> ""
        in 1..0xFFFF -> code.toChar().toString()
        in 0x10000..0x10FFFF -> charArrayOf((0xD7C0 + (code shr 10)).toChar(), (0xDC00 + (code and 0x3FF)).toChar()).concatToString()
        else -> ""
    }
}

/** A feed's notes as plain text and links. Publishers write them, so only
 *  text and http(s) or mailto links are kept: nothing in them is fetched. */
internal fun feedNotes(source: String?): List<Note> {
    val text = source.orEmpty().trim()
    val tags = mutableListOf<IntRange>()
    var next = text.indexOf('<')
    while (next >= 0) {
        val end = tagEnd(text, next)
        if (end > 0) tags.add(next until end)
        next = text.indexOf('<', if (end > 0) end else next + 1)
    }
    val html = tags.isNotEmpty()
    val notes = mutableListOf<Note>()
    var link: String? = null
    var dropping: String? = null
    var breaks = 0
    fun add(raw: String) {
        if (dropping != null) return
        var piece = decoded(if (html) raw.replace(Regex("\\s+"), " ") else raw)
        if (html && (breaks > 0 || notes.isEmpty() || notes.last().text.last().isWhitespace())) piece = piece.trimStart(' ')
        if (piece.isEmpty()) return
        if (breaks > 0 && notes.isNotEmpty()) notes.add(Note("\n".repeat(breaks)))
        breaks = 0
        notes.add(Note(piece, link))
    }
    var at = 0
    for (range in tags) {
        add(text.substring(at, range.first))
        at = range.last + 1
        val tag = text.substring(range)
        val closing = tag.startsWith("</")
        val name = tag.drop(if (closing) 2 else 1).takeWhile { it.isLetterOrDigit() }.lowercase()
        when {
            name.isEmpty() -> {}
            dropping != null -> if (closing && name == dropping) dropping = null
            name in DROPPED -> if (!closing && !tag.endsWith("/>")) dropping = name
            name == "br" -> breaks = (breaks + 1).coerceAtMost(2)
            name in BLOCKS -> breaks = 2
            name == "li" -> if (!closing) { breaks = breaks.coerceAtLeast(1); add("• ") }
            name == "a" -> link = if (closing) null else HREF.find(tag.drop(2))?.groupValues?.drop(1)?.firstOrNull { it.isNotEmpty() }
                ?.let { decoded(it).trim() }?.takeIf { address -> listOf("http://", "https://", "mailto:").any { address.startsWith(it, ignoreCase = true) } }
        }
    }
    add(text.substring(at))
    return notes
}

/** Whether to offer the download. An older server doesn't say, and can only give what it has. */
internal val Episode.keepable get() = canDownload ?: (delivery != "enclosure")
