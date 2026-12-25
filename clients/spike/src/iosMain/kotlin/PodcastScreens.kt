import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import parlour.api.*
import platform.Foundation.NSUserDefaults

private val GAP = 14.dp

/** A podcasts library. Current leaves out shows with nothing left to hear. */
internal class ShowLibrary(private val id: String) {
    val lists = Lists(id, "podcasts")
    var shows by mutableStateOf<List<Show>?>(null)
    var query by mutableStateOf("")
    var current by mutableStateOf(NSUserDefaults.standardUserDefaults.boolForKey("podcasts.current"))
        private set

    fun choose(current: Boolean) {
        this.current = current
        NSUserDefaults.standardUserDefaults.setBool(current, "podcasts.current")
    }

    suspend fun load(api: Phone) {
        val asked = query.trim()
        if (asked.isNotEmpty()) delay(300)
        shows = api.shows(id, asked)
    }
}

internal class ShowPage(show: Show) {
    var show by mutableStateOf(show)
    var whole by mutableStateOf(false)
}

/** An open episode. The player has its own copy while it plays. */
internal class EpisodePage(episode: Episode) {
    var episode by mutableStateOf(episode)
    var chapters by mutableStateOf<List<Chapter>?>(null)

    /** The server may have to ask the publisher for these, so nothing waits for them. */
    suspend fun loadChapters(api: Phone) {
        if (chapters == null) try { chapters = api.chapters(episode.id).asChapters() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* It plays without them. */ }
    }
}

@Composable
private fun Notes(source: String?, lines: Int = Int.MAX_VALUE) {
    val color = MaterialTheme.colorScheme.primary
    val text = remember(source, color) { buildAnnotatedString {
        feedNotes(source).forEach { note ->
            if (note.link == null) append(note.text)
            else withLink(LinkAnnotation.Url(note.link, TextLinkStyles(SpanStyle(color)))) { append(note.text) }
        }
    } }
    if (text.isNotEmpty()) Text(text, maxLines = lines, overflow = TextOverflow.Ellipsis)
}

internal fun LazyListScope.showGrid(api: Phone, shows: List<Show>, columns: Int, enabled: Boolean, open: (String) -> Unit) =
    items(shows.chunked(columns)) { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            row.forEach { show -> key(show.id) { Column(Modifier.weight(1f).clickable(enabled = enabled) { open(show.id) }) {
                ShowCover(api, show.artworkUrl, show.title, Modifier.fillMaxWidth())
                Spacer(Modifier.height(8.dp))
                Text(show.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                (if (show.episodeCount == null) show.author else show.counts)?.let {
                    Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            } } }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }

internal fun LazyListScope.showLibrary(api: Phone, library: ShowLibrary, columns: Int, enabled: Boolean, open: (String) -> Unit, showLists: () -> Unit) {
    showLists()
    item(key = "shows") {
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        // Runs again on coming back, so the counts follow what was heard.
        LaunchedEffect(library.query, tries) {
            failed = false
            try { library.load(api) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(!library.current, { library.choose(false) }, { Text("All") })
                FilterChip(library.current, { library.choose(true) }, { Text("Current") })
            }
            OutlinedTextField(library.query, { library.query = it }, Modifier.fillMaxWidth(), label = { Text("Title or author") }, singleLine = true,
                trailingIcon = { if (library.query.isNotEmpty()) TextButton({ library.query = "" }) { Text("Clear") } })
            if (failed) Retry("Could not load the shows.") { tries++ }
        }
    }
    val shows = library.shows ?: return
    val visible = shows.filter { !library.current || (it.finishedCount ?: 0) < (it.episodeCount ?: 0) }
    if (visible.isEmpty()) item { Text(
        if (shows.isNotEmpty()) "You have played every episode here. Choose All to see the shows."
        else if (library.query.isBlank()) "No shows here yet." else "No show matches that search.") }
    showGrid(api, visible, columns, enabled, open)
}

@Composable
private fun Heading(api: Phone, artwork: String?, title: String, facts: @Composable ColumnScope.() -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
    ShowCover(api, artwork, title, Modifier.width(110.dp))
    Column(verticalArrangement = Arrangement.spacedBy(6.dp), content = facts)
}

internal fun LazyListScope.show(api: Phone, page: ShowPage, enabled: Boolean, open: (Episode) -> Unit, boost: ((Payee) -> Unit)?, change: (suspend () -> Unit) -> Unit) {
    val show = page.show
    item(key = "show") {
        // Again on coming back, so the list follows what was heard.
        LaunchedEffect(page) {
            try { page.show = api.show(show.id) }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { /* The list from before still stands. */ }
        }
        Heading(api, show.artworkUrl, show.title) {
            Text(show.title, style = MaterialTheme.typography.headlineSmall)
            show.author?.let { Text(it, color = MaterialTheme.colorScheme.primary) }
            Quiet(show.counts)
            val facts = show.genres.orEmpty() + listOfNotNull("Explicit".takeIf { show.explicit == true })
            if (facts.isNotEmpty()) Quiet(facts.joinToString(" · "))
        }
    }
    if (!show.description.isNullOrBlank()) item(key = "about") { Column {
        Notes(show.description, if (page.whole) Int.MAX_VALUE else 4)
        TextButton({ page.whole = !page.whole }) { Text(if (page.whole) "Less" else "More") }
    } }
    if (!show.people.isNullOrEmpty()) item(key = "people") { Text(show.people.credited) }
    if (!show.funding.isNullOrEmpty()) item(key = "support") { SupportLinks(show.funding) }
    show.payee?.let { to -> if (boost != null) item(key = "boost") { BoostButton(enabled) { boost(to) } } }
    val episodes = show.episodes.orEmpty()
    if (episodes.isEmpty()) item { Text("The feed lists no episodes yet.") }
    items(episodes, key = { it.id }) { episode ->
        val finished = episode.progress.finished
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f).clickable(enabled = enabled) { open(episode) }.padding(vertical = 6.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Text(episode.title, maxLines = 3, overflow = TextOverflow.Ellipsis,
                    color = if (finished) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface)
                Quiet(episode.facts)
                val length = episode.lengthMs ?: 0
                if (!finished && episode.progress.positionMs > 0 && length > 0)
                    LinearProgressIndicator({ (episode.progress.positionMs.toFloat() / length).coerceIn(0f, 1f) }, Modifier.fillMaxWidth().height(3.dp))
            }
            TextButton({ change {
                val progress = api.progress(episode.id, finished = !finished, episode = true)
                page.show = page.show.copy(episodes = page.show.episodes?.map { if (it.id == episode.id) it.copy(progress = progress) else it })
            } }, Modifier.semantics { contentDescription = "Mark ${episode.title} as ${if (finished) "unplayed" else "played"}" }, enabled = enabled) {
                Text(if (finished) "Mark new" else "Mark played")
            }
        }
    }
}

internal fun LazyListScope.episode(api: Phone, page: EpisodePage, player: BookPlayer?, enabled: Boolean, openShow: (String) -> Unit, openTranscript: () -> Unit,
                                   play: (Long?) -> Unit, kept: Boolean, download: @Composable () -> Unit, boost: ((Payee) -> Unit)?, change: (suspend () -> Unit) -> Unit) {
    val episode = page.episode
    val book = player?.book ?: episode.asBook(page.chapters.orEmpty())
    val here = player?.position ?: book.resumePosition
    val finished = book.progress?.finished == true
    item(key = "episode") {
        LaunchedEffect(page) { page.loadChapters(api) }
        Heading(api, episode.artworkUrl, episode.showTitle) {
            Text(episode.showTitle, Modifier.clickable(enabled = enabled) { openShow(episode.podcastId) }, color = MaterialTheme.colorScheme.primary)
            Text(episode.title, style = MaterialTheme.typography.titleLarge)
            Quiet(episode.copy(progress = book.progress ?: episode.progress, lengthMs = book.durationMs.takeIf { it > 0 }).facts)
        }
    }
    if (player != null) item(key = "controls") { Controls(player) }
    else item(key = "play") { Button({ play(null) }, Modifier.fillMaxWidth(), enabled = enabled) {
        Text(if (here > 0) "Resume at ${clockTime(here)}" else "Play")
    } }
    if (episode.delivery == "enclosure" && !kept) item { Quiet("The server doesn't have this episode. It streams from its publisher.") }
    if (episode.keepable) item(key = "download") { download() }
    item(key = "manage") {
        fun manage(restart: Boolean, write: suspend () -> BookProgress) = change {
            val progress = write()
            page.episode = page.episode.copy(progress = progress)
            player?.changed(book.copy(progress = progress), restart)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Picker("More", listOf(
                // Un-playing puts the place back to the start, as on the web.
                (if (finished) "Mark as unplayed" else "Mark as played") to { manage(finished) { api.progress(episode.id, finished = !finished, episode = true) } },
                "Start over" to { manage(true) { api.startOver(episode.id, episode = true); BookProgress(positionMs = 0, finished = false) } },
            ))
            AddToPlaylist(api, episode.libraryId, episode = episode.id, enabled = enabled)
        }
    }
    val transcripts = episode.transcripts.orEmpty()
    if (transcripts.any { it.ready }) item(key = "transcript") { OutlinedButton(openTranscript, Modifier.fillMaxWidth(), enabled = enabled) { Text("Transcript") } }
    else if (transcripts.isNotEmpty()) item(key = "transcript") { Quiet("The feed lists a transcript for this episode, but Parlour doesn't have it yet.") }
    if (!episode.people.isNullOrEmpty()) item(key = "people") { Text(episode.people.credited) }
    if (!episode.funding.isNullOrEmpty()) item(key = "support") { SupportLinks(episode.funding) }
    episode.payee?.let { to -> if (boost != null) item(key = "boost") { BoostButton(enabled) { boost(to) } } }
    if (!episode.description.isNullOrBlank()) item(key = "notes") { Notes(episode.description) }
    chapters(book, here, enabled, play)
}
