package org.parlour.phone

import Lists
import BoostButton
import DownloadLine
import Payee
import payee
import keepable
import android.content.SharedPreferences
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import asBook
import asChapters
import clockTime
import counts
import credited
import facts
import feedNotes
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import parlour.api.*
import resumePosition

/** A podcasts library. Current leaves out shows with nothing left to hear. */
@Stable
internal class ShowLibrary(private val id: String, private val settings: SharedPreferences) {
    val lists = Lists(id, "podcasts")
    var shows by mutableStateOf<List<Show>?>(null)
    var query by mutableStateOf("")
    var current by mutableStateOf(settings.getBoolean("podcasts.current", false))
        private set

    fun choose(current: Boolean) {
        this.current = current
        settings.edit().putBoolean("podcasts.current", current).apply()
    }

    suspend fun load(api: Connection) {
        val asked = query.trim()
        if (asked.isNotEmpty()) delay(300)
        shows = api.phone.shows(id, asked)
    }
}

@Stable
internal class ShowPage(show: Show) {
    var show by mutableStateOf(show)
    var whole by mutableStateOf(false)
}

/** An open episode. The player has its own copy while it plays. */
@Stable
internal class EpisodePage(episode: Episode) {
    var episode by mutableStateOf(episode)
    var chapters by mutableStateOf<List<Chapter>?>(null)

    /** The server may have to ask the publisher for these, so nothing waits for them. */
    suspend fun loadChapters(api: Connection) {
        if (chapters == null) try { chapters = api.phone.chapters(episode.id).asChapters() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* It plays without them. */ }
    }
}

@Composable
internal fun Quiet(text: String, lines: Int = Int.MAX_VALUE) = Text(text, style = MaterialTheme.typography.bodySmall,
    color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = lines, overflow = TextOverflow.Ellipsis)

@Composable
private fun Notes(source: String?, lines: Int = Int.MAX_VALUE) {
    val color = MaterialTheme.colorScheme.primary
    val notes = remember(source) { feedNotes(source) }
    // A TV has no browser for the links, and the remote scrolls by stopping at each paragraph.
    if (isTv) Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        val parts = remember(notes) { notes.joinToString("") { it.text }.split('\n').filter { it.isNotBlank() } }
        if (lines == Int.MAX_VALUE) parts.forEach { Text(it, Modifier.remoteStop()) }
        else Text(parts.joinToString("\n"), maxLines = lines, overflow = TextOverflow.Ellipsis)
    } else {
        val text = remember(notes, color) { buildAnnotatedString { notes.forEach { note ->
            val link = note.link
            if (link == null) append(note.text) else withLink(LinkAnnotation.Url(link, TextLinkStyles(SpanStyle(color)))) { append(note.text) }
        } } }
        if (text.isNotEmpty()) Text(text, maxLines = lines, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
internal fun ShowTile(api: Connection, show: Show, modifier: Modifier, open: () -> Unit) = ShelfCard(modifier, open) {
    ShowCover(api, show.artworkUrl, show.title, Modifier.fillMaxWidth())
    Text(show.title, Modifier.padding(top = 6.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
    // Search doesn't count episodes.
    (if (show.episodeCount == null) show.author else show.counts)?.let { Quiet(it, 2) }
}

internal fun LazyListScope.showLibrary(api: Connection, page: Page, library: ShowLibrary, columns: Int, open: (Show) -> Unit, showLists: () -> Unit) {
    showLists()
    item(key = "shows") {
        var tries by remember { mutableIntStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        // Runs again on coming back, so the counts follow what was heard.
        LaunchedEffect(library.query, tries) {
            failed = false
            try { library.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!library.current, { library.choose(false) }, { Text("All") }, Modifier.remoteFocus(page.left == null && !library.current))
                FilterChip(library.current, { library.choose(true) }, { Text("Current") }, Modifier.remoteFocus(page.left == null && library.current))
            }
            OutlinedTextField(library.query, { library.query = it }, Modifier.fillMaxWidth().remoteField().remoteFocus(), label = { Text("Title or author") }, singleLine = true,
                trailingIcon = if (isTv || library.query.isEmpty()) null else ({ TextButton({ library.query = "" }) { Text("Clear") } }))
            if (failed) Retry("Could not load the shows.") { tries++ }
        }
    }
    val shows = library.shows ?: return
    val visible = shows.filter { !library.current || (it.finishedCount ?: 0) < (it.episodeCount ?: 0) }
    if (visible.isEmpty()) item { Text(
        if (shows.isNotEmpty()) "You have played every episode here. Choose All to see the shows."
        else if (library.query.isBlank()) "No shows here yet." else "No show matches that search.") }
    tileGrid(page, visible, columns, Show::id, open) { show, modifier, click -> ShowTile(api, show, modifier, click) }
}

@Composable
private fun Top(api: Connection, artwork: String?, title: String, facts: @Composable ColumnScope.() -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
    ShowCover(api, artwork, title, Modifier.width(110.dp))
    Column(verticalArrangement = Arrangement.spacedBy(6.dp), content = facts)
}

internal fun LazyListScope.show(api: Connection, page: Page, open: ShowPage, enabled: Boolean, openEpisode: (Episode) -> Unit, boost: ((Payee) -> Unit)?, change: (suspend () -> Unit) -> Unit) {
    val show = open.show
    item(key = "show") {
        // Again on coming back, so the list follows what was heard.
        LaunchedEffect(open) {
            try { open.show = api.phone.show(show.id) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* The list from before still stands. */ }
        }
        Top(api, show.artworkUrl, show.title) {
            Text(show.title, style = MaterialTheme.typography.headlineSmall)
            show.author?.let { Text(it, color = MaterialTheme.colorScheme.primary) }
            Quiet(show.counts)
            val facts = show.genres.orEmpty() + listOfNotNull("Explicit".takeIf { show.explicit == true })
            if (facts.isNotEmpty()) Quiet(facts.joinToString(" · "))
        }
    }
    if (!show.description.isNullOrBlank()) item(key = "about") { Column {
        Notes(show.description, if (open.whole) Int.MAX_VALUE else 4)
        TextButton({ open.whole = !open.whole }, Modifier.remoteFocus()) { Text(if (open.whole) "Less" else "More") }
    } }
    if (!show.people.isNullOrEmpty()) item(key = "people") { Text(show.people.credited, Modifier.remoteStop()) }
    if (!show.funding.isNullOrEmpty()) item(key = "support") { SupportLinks(show.funding) }
    show.payee?.let { to -> if (boost != null) item(key = "boost") { BoostButton(enabled) { boost(to) } } }
    val episodes = show.episodes.orEmpty()
    if (episodes.isEmpty()) item { Text("The feed lists no episodes yet.") }
    itemsIndexed(episodes, key = { _, it -> it.id }) { i, episode ->
        val finished = episode.progress.finished
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            val back = if (page.left == null) i == 0 else page.left == episode.id
            Column(Modifier.weight(1f).remoteFocus(back).clickable(enabled = enabled) { page.left = episode.id; openEpisode(episode) }
                .padding(horizontal = if (isTv) 8.dp else 0.dp, vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(episode.title, maxLines = 3, overflow = TextOverflow.Ellipsis,
                    color = if (finished) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface)
                Quiet(episode.facts)
                val length = episode.lengthMs ?: 0
                if (!finished && episode.progress.positionMs > 0 && length > 0)
                    LinearProgressIndicator({ (episode.progress.positionMs.toFloat() / length).coerceIn(0f, 1f) }, Modifier.fillMaxWidth().height(3.dp))
            }
            TextButton({ change {
                val progress = api.phone.progress(episode.id, finished = !finished, episode = true)
                open.show = open.show.copy(episodes = open.show.episodes?.map { if (it.id == episode.id) it.copy(progress = progress) else it })
            } }, Modifier.remoteFocus().semantics { contentDescription = "Mark ${episode.title} as ${if (finished) "unplayed" else "played"}" }, enabled = enabled) {
                Text(if (finished) "Mark new" else "Mark played")
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.episode(api: Connection, page: Page, open: EpisodePage, listening: Listening, enabled: Boolean, openShow: (String) -> Unit, openTranscript: () -> Unit,
                                   play: (Long?) -> Unit, boost: ((Payee) -> Unit)?, change: (suspend () -> Unit) -> Unit) {
    val episode = open.episode
    val player = listening.player?.takeIf { it.book.id == episode.id }
    val book = player?.book ?: episode.asBook(open.chapters.orEmpty())
    val finished = book.progress?.finished == true
    item(key = "episode") {
        LaunchedEffect(open) { open.loadChapters(api) }
        Top(api, episode.artworkUrl, episode.showTitle) {
            Text(episode.showTitle, Modifier.remoteFocus().clickable(enabled = enabled) { openShow(episode.podcastId) }
                .padding(if (isTv) 6.dp else 0.dp), color = MaterialTheme.colorScheme.primary)
            Text(episode.title, style = MaterialTheme.typography.titleLarge)
            Quiet(episode.copy(progress = book.progress ?: episode.progress, lengthMs = book.durationMs.takeIf { it > 0 }).facts)
        }
    }
    val first = page.left == null
    item(key = "player") {
        if (player != null) Controls(listening, player, first)
        else Button({ page.left = null; play(null) }, Modifier.fillMaxWidth().remoteFocus(first), enabled = enabled) {
            Text(if (book.resumePosition > 0) "Resume at ${clockTime(book.resumePosition)}" else "Play")
        }
        // Only once: scrolling back up shouldn't pull the remote here.
        LaunchedEffect(player == null) { page.left = "player" }
    }
    if (episode.delivery == "enclosure" && api.keep?.find(episode.id)?.copy == null) item { Quiet("The server doesn't have this episode. It streams from its publisher.") }
    item(key = "manage") {
        fun manage(restart: Boolean, write: suspend () -> BookProgress) = change {
            val progress = write()
            open.episode = open.episode.copy(progress = progress)
            player?.changed(book.copy(progress = progress), restart)
        }
        if (episode.keepable) api.keep?.let { DownloadLine(it, episode.id, true, episode.title, episode.showTitle, listening::remove) }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Un-playing puts the place back to the start, as on the web.
            OutlinedButton({ manage(finished) { api.phone.progress(episode.id, finished = !finished, episode = true) } }, Modifier.remoteFocus(), enabled = enabled) {
                Text(if (finished) "Mark as unplayed" else "Mark as played")
            }
            if (finished || (player?.position ?: book.resumePosition) > 0) OutlinedButton({
                manage(true) { api.phone.startOver(episode.id, episode = true); BookProgress(positionMs = 0, finished = false) }
            }, Modifier.remoteFocus(), enabled = enabled) { Text("Start over") }
            AddToPlaylist(api, episode.libraryId, episode = episode.id)
        }
    }
    val transcripts = episode.transcripts.orEmpty()
    if (transcripts.any { it.ready }) item(key = "transcript") {
        OutlinedButton({ page.left = "transcript"; openTranscript() }, Modifier.fillMaxWidth().remoteFocus(page.left == "transcript"), enabled = enabled) { Text("Transcript") }
    } else if (transcripts.isNotEmpty()) item(key = "transcript") { Quiet("The feed lists a transcript for this episode, but Parlour doesn't have it yet.") }
    if (!episode.people.isNullOrEmpty()) item(key = "people") { Text(episode.people.credited, Modifier.remoteStop()) }
    if (!episode.funding.isNullOrEmpty()) item(key = "support") { SupportLinks(episode.funding) }
    episode.payee?.let { to -> if (boost != null) item(key = "boost") { BoostButton(enabled) { boost(to) } } }
    if (!episode.description.isNullOrBlank()) item(key = "notes") { Notes(episode.description) }
    chapters(book, enabled, { player?.position ?: book.resumePosition }, play)
}
