import parlour.api.*

/** "3 books · 1 finished" */
internal val Series.counts get() = listOfNotNull(bookCount(bookCount), finishedCount?.takeIf { it > 0 }?.let { "$it finished" }).joinToString(" · ")

/** The authors across the series' books, in order of appearance. */
internal val Series.authors get() = books.orEmpty().flatMap { it.authorRefs.orEmpty() }.distinctBy { it.id }

/** "Book 2", or null when it has no number in that series. */
internal fun Book.placeIn(series: String) = this.series.orEmpty().find { it.id == series }?.sequence?.let { "Book $it" }

internal fun initials(name: String) = name.split(' ').filter { it.isNotEmpty() }.take(2).joinToString("") { it.take(1).uppercase() }

/** Time heard, rounded down: "45 s", "12 min", "2 h", "2 h 5 min". */
internal fun heardTime(ms: Long): String {
    val seconds = ms.coerceAtLeast(0) / 1000
    val minutes = seconds / 60
    return when {
        seconds < 60 -> "$seconds s"
        minutes < 60 -> "$minutes min"
        minutes % 60 == 0L -> "${minutes / 60} h"
        else -> "${minutes / 60} h ${minutes % 60} min"
    }
}

/** What each of [dates] ("2026-12-23") heard: the server leaves out days with nothing. */
internal fun ListeningStats.on(dates: List<String>) = days.associate { it.date to it.listenedMs }.let { heard -> dates.map { heard[it] ?: 0 } }

internal val ListeningSession.name get() = listOfNotNull(showTitle, title).joinToString(" · ")

/** "0:00 to 12:30 (end) · 12 min" */
internal val ListeningSession.span get() = "${clockTime(startPositionMs)} to ${clockTime(positionMs)}" +
    (if (durationMs?.let { it > 0 && positionMs >= it } == true) " (end)" else "") + " · ${heardTime(listenedMs)}"

internal val ListeningSession.device get() = listOfNotNull(clientName, deviceName).filter { it.isNotEmpty() }.joinToString(" · ")
