import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import parlour.api.*
import platform.Foundation.*

private const val DAYS = 14
private const val TOP = 5

/** What this profile has listened to, on every device. */
internal class ListeningPage {
    var stats by mutableStateOf<ListeningStats?>(null)
    var sessions by mutableStateOf<List<ListeningSession>?>(null)
    var before by mutableStateOf<String?>(null)
    var everyBook by mutableStateOf(false)
    var everyShow by mutableStateOf(false)
    private var older = false

    suspend fun load(api: Phone) {
        stats = api.listening(NSTimeZone.localTimeZone.name)
        // Coming back must not lose the older ones, or the place in them.
        if (older) return
        val page = api.sessions()
        sessions = page.sessions; before = page.nextBefore
    }

    suspend fun more(api: Phone) {
        val page = api.sessions(before ?: return)
        older = true
        sessions = sessions.orEmpty() + page.sessions; before = page.nextBefore
    }
}

private fun dates(format: String, fixed: Boolean) = NSDateFormatter().apply {
    if (fixed) { locale = NSLocale("en_US_POSIX"); dateFormat = format } else setLocalizedDateFormatFromTemplate(format)
}

/** The last [DAYS] days, today first: as the server names them, and as people do. */
private fun lastDays(): List<Pair<String, String>> {
    val key = dates("yyyy-MM-dd", fixed = true)
    val label = dates("EEEdMMM", fixed = false)
    return (0 until DAYS).mapNotNull { ago ->
        NSCalendar.currentCalendar.dateByAddingUnit(NSCalendarUnitDay, -ago.toLong(), NSDate(), 0u)
            ?.let { key.stringFromDate(it) to if (ago == 0) "Today" else label.stringFromDate(it) }
    }
}

/** The server's UTC time in this phone's zone and style. */
private fun localTime(time: String): String {
    // Whole seconds: the server's fractions vary in length.
    val date = NSISO8601DateFormatter().dateFromString(time.take(19) + "Z") ?: return time.take(10)
    return NSDateFormatter.localizedStringFromDate(date, NSDateFormatterMediumStyle, NSDateFormatterShortStyle)
}

@Composable
private fun Entry(title: String, lines: List<String>, enabled: Boolean, open: () -> Unit, cover: @Composable (Modifier) -> Unit) =
    Row(Modifier.fillMaxWidth().clickable(enabled = enabled, onClick = open), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        cover(Modifier.width(48.dp))
        Column(Modifier.weight(1f)) {
            Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis)
            lines.filter { it.isNotEmpty() }.forEach { Quiet(it) }
        }
    }

private fun <T> LazyListScope.top(title: String, all: List<T>, every: Boolean, show: () -> Unit, entry: @Composable (T) -> Unit) {
    if (all.isEmpty()) return
    item { Text(title, style = MaterialTheme.typography.titleLarge) }
    items(if (every) all else all.take(TOP)) { entry(it) }
    if (!every && all.size > TOP) item { TextButton(show) { Text("Show all ${all.size}") } }
}

internal fun LazyListScope.listening(api: Phone, page: ListeningPage, enabled: Boolean, openBook: (String) -> Unit, openEpisode: (String) -> Unit,
                                     openShow: (String) -> Unit, change: (suspend () -> Unit) -> Unit) {
    item(key = "listening") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        // Runs again on coming back.
        LaunchedEffect(page, tries) {
            failed = false
            try { page.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column {
            Quiet("Only this profile, on every device. Time counts while a book or an episode plays.")
            if (failed) Retry("Could not load your listening.") { tries++ }
        }
    }
    val stats = page.stats ?: return
    item(key = "totals") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("Today" to heardTime(stats.todayMs), "All time" to heardTime(stats.totalMs), "Days listened" to "${stats.daysListened}", "Sessions" to "${stats.sessions}")
            .chunked(2).forEach { pair -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { pair.forEach { (label, value) ->
                Column(Modifier.weight(1f).clip(RoundedCornerShape(12.dp)).background(Color(0xff171921)).semantics(mergeDescendants = true) {}.padding(12.dp)) {
                    Quiet(label)
                    Text(value, style = MaterialTheme.typography.titleLarge)
                }
            } } }
    } }
    item(key = "days") {
        val days = remember(stats) { lastDays() }
        val heard = stats.on(days.map { it.first })
        val longest = heard.max().coerceAtLeast(1)
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text("The last $DAYS days", style = MaterialTheme.typography.titleLarge)
            days.zip(heard).forEach { (day, ms) -> Row(Modifier.semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically) {
                Text(day.second, Modifier.width(92.dp), style = MaterialTheme.typography.bodySmall)
                Box(Modifier.weight(1f)) {
                    if (ms > 0) Box(Modifier.fillMaxWidth(ms.toFloat() / longest).height(10.dp).clip(RoundedCornerShape(3.dp)).background(MaterialTheme.colorScheme.primary))
                }
                Text(if (ms > 0) heardTime(ms) else "None", Modifier.width(84.dp), style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.End)
            } }
        }
    }
    top("By book", stats.books, page.everyBook, { page.everyBook = true }) { book ->
        Entry(book.title, listOf("${heardTime(book.listenedMs)} over ${counted(book.sessions, "session")}", "Last ${localTime(book.lastListenedAt)}"), enabled, { openBook(book.itemId) }) {
            PosterCover(api, book.itemId.takeIf { book.hasCover == true }, book.title, it)
        }
    }
    top("By show", stats.shows, page.everyShow, { page.everyShow = true }) { show ->
        Entry(show.title, listOf("${heardTime(show.listenedMs)} over ${counted(show.episodes, "episode")}", "Last ${localTime(show.lastListenedAt)}"), enabled, { openShow(show.podcastId) }) {
            ShowCover(api, show.artworkUrl, show.title, it)
        }
    }
    item { Text("History", style = MaterialTheme.typography.titleLarge) }
    val sessions = page.sessions ?: return
    if (sessions.isEmpty()) item { Text("Nothing yet. Play an audiobook or a podcast episode and it shows up here.") }
    items(sessions, key = { it.id }) { session ->
        Entry(session.name, listOf(localTime(session.startedAt) + if (session.live) " · now" else "", session.span, session.device), enabled,
            { session.itemId?.let(openBook) ?: session.episodeId?.let(openEpisode) }) {
            if (session.itemId != null) PosterCover(api, session.itemId.takeIf { session.hasCover == true }, session.title, it)
            else ShowCover(api, session.artworkUrl, session.name, it)
        }
    }
    if (page.before != null) item(key = "older") { OutlinedButton({ change { page.more(api) } }, enabled = enabled) { Text("Load older") } }
}
