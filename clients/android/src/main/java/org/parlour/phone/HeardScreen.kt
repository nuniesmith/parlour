package org.parlour.phone

import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import SideButton
import counted
import device
import spokenLength
import kotlinx.coroutines.CancellationException
import name
import on
import parlour.api.*
import span
import java.time.*
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException
import java.time.format.FormatStyle
import java.util.Locale

private const val DAYS = 14
private const val TOP = 5

/** What this profile has listened to, on every device. */
@Stable
internal class HeardPage {
    var stats by mutableStateOf<ListeningStats?>(null)
    var sessions by mutableStateOf<List<ListeningSession>?>(null)
    var before by mutableStateOf<String?>(null)
    var everyBook by mutableStateOf(false)
    var everyShow by mutableStateOf(false)
    private var older = false

    suspend fun load(api: Connection) {
        stats = api.phone.listening(ZoneId.systemDefault().id)
        // Coming back must not lose the older ones, or the place in them.
        if (older) return
        val page = api.phone.sessions()
        sessions = page.sessions; before = page.nextBefore
    }

    /** The first of the older ones. */
    suspend fun more(api: Connection): String? {
        val page = api.phone.sessions(before ?: return null)
        older = true
        sessions = sessions.orEmpty() + page.sessions; before = page.nextBefore
        return page.sessions.firstOrNull()?.id
    }
}

/** The last [DAYS] days, today first: as the server names them, and as people do. */
private fun lastDays(): List<Pair<String, String>> {
    val label = DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), "EEEdMMM"))
    val today = LocalDate.now()
    return (0 until DAYS).map { ago -> today.minusDays(ago.toLong()).let { "$it" to if (ago == 0) "Today" else label.format(it) } }
}

/** The server's UTC time in this device's zone and style. */
private fun localTime(time: String): String = try {
    DateTimeFormatter.ofLocalizedDateTime(FormatStyle.MEDIUM, FormatStyle.SHORT).format(Instant.parse(time.take(19) + "Z").atZone(ZoneId.systemDefault()))
} catch (_: DateTimeParseException) { time.take(10) }

@Composable
private fun Entry(page: Page, id: String, title: String, lines: List<String>, open: () -> Unit, cover: @Composable (Modifier) -> Unit) =
    Row(Modifier.fillMaxWidth().remoteFocus(page.left == id).clickable { page.left = id; open() }.padding(if (isTv) 6.dp else 0.dp),
        Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        cover(Modifier.width(48.dp))
        Column(Modifier.weight(1f)) {
            Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis)
            lines.filter { it.isNotEmpty() }.forEach { Quiet(it) }
        }
    }

private fun <T> LazyListScope.top(page: Page, title: String, all: List<T>, id: (T) -> String, every: Boolean, show: () -> Unit, entry: @Composable (T) -> Unit) {
    if (all.isEmpty()) return
    item { Text(title, style = MaterialTheme.typography.titleLarge) }
    items(if (every) all else all.take(TOP), key = id) { entry(it) }
    // The button goes away, so the remote moves on to the first it brought.
    if (!every && all.size > TOP) item { TextButton({ page.left = id(all[TOP]); show() }, Modifier.remoteFocus()) { Text("Show all ${all.size}") } }
}

/** [change] runs a request and shows its error. */
internal fun LazyListScope.heard(api: Connection, page: Page, open: HeardPage, openBook: (String) -> Unit, openEpisode: (String) -> Unit,
                                 openShow: (String) -> Unit, change: (suspend () -> Unit) -> Unit) {
    item(key = "heard") {
        var tries by remember { mutableIntStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        // Runs again on coming back.
        LaunchedEffect(open, tries) {
            failed = false
            try { open.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column {
            Quiet("Only this profile, on every device. Time counts while a book or an episode plays.")
            if (failed) Retry("Could not load your listening.") { tries++ }
        }
    }
    val stats = open.stats ?: return
    item(key = "totals") { Column(if (isTv) Modifier.remoteFocus(page.left == null).focusable() else Modifier, Arrangement.spacedBy(8.dp)) {
        listOf("Today" to spokenLength(stats.todayMs), "All time" to spokenLength(stats.totalMs), "Days listened" to "${stats.daysListened}", "Sessions" to "${stats.sessions}")
            .chunked(if (isTv) 4 else 2).forEach { part -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { part.forEach { (label, value) ->
                Column(Modifier.weight(1f).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surface).semantics(mergeDescendants = true) {}.padding(12.dp)) {
                    Quiet(label)
                    Text(value, style = MaterialTheme.typography.titleLarge)
                }
            } } }
    } }
    item(key = "days") {
        val days = remember(stats) { lastDays() }
        val heard = stats.on(days.map { it.first })
        val longest = heard.max().coerceAtLeast(1)
        Column(Modifier.remoteStop().padding(horizontal = if (isTv) 8.dp else 0.dp, vertical = if (isTv) 4.dp else 0.dp), Arrangement.spacedBy(4.dp)) {
            Text("The last $DAYS days", style = MaterialTheme.typography.titleLarge)
            days.zip(heard).forEach { (day, ms) -> Row(Modifier.semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically) {
                Text(day.second, Modifier.width(92.dp), style = MaterialTheme.typography.bodySmall)
                Box(Modifier.weight(1f)) {
                    if (ms > 0) Box(Modifier.fillMaxWidth(ms.toFloat() / longest).height(10.dp).clip(RoundedCornerShape(3.dp)).background(MaterialTheme.colorScheme.primary))
                }
                Text(if (ms > 0) spokenLength(ms) else "None", Modifier.width(84.dp), style = MaterialTheme.typography.bodySmall, textAlign = TextAlign.End)
            } }
        }
    }
    top(page, "By book", stats.books, { it.itemId }, open.everyBook, { open.everyBook = true }) { book ->
        Entry(page, book.itemId, book.title, listOf("${spokenLength(book.listenedMs)} over ${counted(book.sessions, "session")}", "Last ${localTime(book.lastListenedAt)}"), { openBook(book.itemId) }) {
            PosterCover(api, book.itemId.takeIf { book.hasCover == true }, book.title, it)
        }
    }
    top(page, "By show", stats.shows, { it.podcastId }, open.everyShow, { open.everyShow = true }) { show ->
        Entry(page, show.podcastId, show.title, listOf("${spokenLength(show.listenedMs)} over ${counted(show.episodes, "episode")}", "Last ${localTime(show.lastListenedAt)}"), { openShow(show.podcastId) }) {
            ShowCover(api, show.artworkUrl, show.title, it)
        }
    }
    item { Text("History", style = MaterialTheme.typography.titleLarge) }
    val sessions = open.sessions ?: return
    if (sessions.isEmpty()) item { Text("Nothing yet. Play an audiobook or a podcast episode and it shows up here.") }
    items(sessions, key = { it.id }) { session ->
        Entry(page, session.id, session.name, listOf(localTime(session.startedAt) + if (session.live) " · now" else "", session.span, session.device),
            { session.itemId?.let(openBook) ?: session.episodeId?.let(openEpisode) }) {
            if (session.itemId != null) PosterCover(api, session.itemId.takeIf { session.hasCover == true }, session.title, it)
            else ShowCover(api, session.artworkUrl, session.name, it)
        }
    }
    if (open.before != null) item(key = "older") {
        SideButton({ change { open.more(api)?.let { page.left = it } } }, Modifier.remoteFocus()) { Text("Load older") }
    }
}
