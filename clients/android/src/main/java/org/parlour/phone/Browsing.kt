package org.parlour.phone

import BoostPage
import PaymentsPage
import DownloadLine
import edition
import LyricsPage
import NextDownloads
import keptTitle
import Finder
import LIBRARY_PAGE
import LibraryTitles
import MusicLibrary
import RecentSearches
import offered
import Preference
import SIGNALS
import Tab
import TitleFilter
import Wish
import WideCard
import ChildRow
import WatchedMark
import android.util.LruCache
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import listed
import named
import facts
import playLabel
import episodeLabel
import foundNothing
import hasBackdrop
import label
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first
import parlour.api.*
import posterId
import queryValue

internal val GAP = 14.dp

/** As many covers across as fit at 104 dp: three on a phone held upright. */
internal fun coverColumns(width: Dp) = ((width + GAP) / (104.dp + GAP)).toInt().coerceAtLeast(2)

internal fun Connection.titles(library: String) = LibraryTitles({ read("libraries/$library/filters") }) { filter, after ->
    read("libraries/$library/items?${filter.query}&limit=$LIBRARY_PAGE" + after?.let { "&after=$it" }.orEmpty())
}

internal fun Connection.finder() = Finder(phone::said) { read<Browse>("search?q=${queryValue(it)}") }

/** One screen on the back stack. It keeps its own scroll position. */
@Stable
internal class Page(val title: String, browse: Browse? = null, detail: Video? = null, val context: String? = null,
                    val library: LibraryTitles? = null, val finder: Finder? = null,
                    val books: BookLibrary? = null, val book: BookPage? = null,
                    val shows: ShowLibrary? = null, val show: ShowPage? = null, val episode: EpisodePage? = null, val transcript: TranscriptPage? = null,
                    val playlist: PlaylistPage? = null, val collection: CollectionPage? = null,
                    val series: SeriesPage? = null, val author: AuthorPage? = null, val listened: HeardPage? = null, val preferences: Boolean = false, val preference: Preference? = null, val tab: Tab? = null,
                    val discover: Boolean = false, val requests: Boolean = false, val wish: Wish? = null,
                    val live: LivePage? = null, val programme: ProgrammePage? = null, val radio: RadioPage? = null, val downloads: Boolean = false,
                    val music: MusicLibrary? = null, val album: Album? = null, val artist: MusicArtist? = null, val nowPlaying: Boolean = false, val lyrics: LyricsPage? = null,
                    val boost: BoostPage? = null, val payments: PaymentsPage? = null) {
    var browse by mutableStateOf(browse)
    var detail by mutableStateOf(detail)
    /** The edition chosen here (D158), by its file. */
    var edition by mutableStateOf<String?>(null)
    /** More like [detail], once it is known. */
    var related by mutableStateOf<List<Video>?>(null)
    /** The episode a show's Play button opens. */
    var next by mutableStateOf<Video?>(null)
    /** The title last opened from here, and the [Personal.changes] this page shows. */
    var opened: String? = null
    var shown: Int? = null
    val scroll = LazyListState()
    /** The book or episode this page is about. */
    val heard get() = book?.book?.id ?: episode?.episode?.id
    /** What was opened from here, so the remote comes back to it. */
    var left: String? = null
    /** The search box. */
    val field = FocusRequester()
}

/** Pictures shown lately, so scrolling back doesn't load them again: the
 *  server sends artwork without cache headers. */
private val shown = object : LruCache<String, ImageBitmap>((Runtime.getRuntime().maxMemory() / 8).toInt()) {
    override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4
}

@Composable
internal fun artwork(api: Connection, path: String?) = artwork(path, api::cover)

@Composable
internal fun artwork(path: String?, load: suspend (String) -> ByteArray): ImageBitmap? = key(path) {
    produceState(path?.let(shown::get)) {
        if (path != null && value == null) try {
            val bytes = load(path)
            value = withContext(Dispatchers.Default) { decoded(bytes)?.asImageBitmap() }
                ?.also { shown.put(path, it) }
        } catch (_: java.io.IOException) { /* Keep the title. */ }
        catch (_: HttpFailure) { /* Artwork is optional. */ }
    }.value
}

@Composable
private fun Poster(api: Connection, video: Video, modifier: Modifier) {
    val image = artwork(api, video.posterId?.let { "items/$it/artwork/poster?v=w300" })
    Box(modifier.aspectRatio(2f / 3).clip(RoundedCornerShape(10.dp))) {
        if (image != null) Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0xff405465), Color(0xff171921)))), Alignment.Center) {
            Text(video.title.take(1), style = MaterialTheme.typography.headlineLarge, color = MaterialTheme.colorScheme.primary)
        }
    }
}

@Composable
private fun Cover(api: Connection, video: Video, modifier: Modifier, open: () -> Unit) {
    // An episode reads as its show first, as on the web.
    val show = video.seriesTitle
    val line = if (video.available == false) "Unavailable"
        else if (show != null) video.named
        else video.year?.toString() ?: video.kind.replaceFirstChar { it.uppercase() }
    ShelfCard(modifier, open) {
        Box { Poster(api, video, Modifier.fillMaxWidth()); WatchedMark(video) }
        Text(show ?: video.title, Modifier.padding(top = 6.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A titled row of covers; nothing when it is empty. */
internal fun LazyListScope.shelf(api: Connection, page: Page, title: String, videos: List<Video>?, open: (Video) -> Unit, key: String? = null) =
    tileShelf(page, title, videos, Video::id, open, key) { video, modifier, click -> Cover(api, video, modifier, click) }

/** [key] keeps the remote on a tile when rows come and go above it. */
internal fun <T> LazyListScope.tileShelf(page: Page, title: String, all: List<T>?, id: (T) -> String, open: (T) -> Unit, key: String? = null, titled: Boolean = true, width: Dp = if (isTv) 112.dp else 126.dp,
                                         tile: @Composable (T, Modifier, () -> Unit) -> Unit) {
    if (all.isNullOrEmpty()) return
    item(key) { Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (titled) Text(title, style = MaterialTheme.typography.titleLarge)
        val back = remember { all.indexOfFirst { page.left == "$title/${id(it)}" } }
        LazyRow(state = rememberLazyListState(back.coerceAtLeast(0)), horizontalArrangement = Arrangement.spacedBy(GAP),
            contentPadding = PaddingValues(vertical = 6.dp)) {
            itemsIndexed(all) { i, one ->
                tile(one, Modifier.width(width).remoteFocus(i == back)) { page.left = "$title/${id(one)}"; open(one) }
            }
        }
    } }
}

/** Continue watching on a phone, as wide pictures. */
internal fun LazyListScope.wideShelf(api: Connection, title: String, videos: List<Video>?, open: (Video) -> Unit) {
    if (videos.isNullOrEmpty()) return
    item(key = "continue_watching") { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            items(videos, key = { it.id }) { video -> WideCard(video, Modifier.width(250.dp), true, open) { modifier ->
                artwork(api, video.wideArtwork ?: video.posterId?.let { "items/$it/artwork/poster?v=w300" })
                    ?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
            } }
        }
    } }
}

private fun LazyListScope.grid(api: Connection, page: Page, videos: List<Video>, columns: Int, open: (Video) -> Unit) =
    tileGrid(page, videos, columns, Video::id, open) { video, modifier, click -> Cover(api, video, modifier, click) }

internal fun <T> LazyListScope.tileGrid(page: Page, all: List<T>, columns: Int, id: (T) -> String, open: (T) -> Unit,
                                        tile: @Composable (T, Modifier, () -> Unit) -> Unit) =
    items(all.chunked(columns)) { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            row.forEach { one -> key(id(one)) {
                tile(one, Modifier.weight(1f).remoteFocus(page.left == id(one))) { page.left = id(one); open(one) }
            } }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }

@Composable
internal fun Retry(message: String, retry: () -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
    Text(message, Modifier.weight(1f), color = MaterialTheme.colorScheme.error)
    TextButton(retry, Modifier.remoteFocus()) { Text("Retry") }
}

/** A list to pick one thing from. It starts at the [chosen] one. */
@Composable
internal fun ChoiceDialog(title: String, names: List<String>, chosen: Int, close: () -> Unit, choose: (Int) -> Unit) {
    AlertDialog(close, confirmButton = { TextButton(close, Modifier.remoteFocus()) { Text("Close") } }, title = { Text(title) }, text = {
        LazyColumn(state = rememberLazyListState(chosen.coerceAtLeast(0))) {
            itemsIndexed(names) { i, name ->
                Row(Modifier.fillMaxWidth().remoteFocus(i == chosen.coerceAtLeast(0))
                    .selectable(i == chosen, role = Role.RadioButton) { choose(i) }.padding(vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(i == chosen, null)
                    Text(name, Modifier.padding(start = 12.dp))
                }
            }
        }
    })
}

/** One filter; nothing when it has no value to offer. A single one still
 *  leaves out the titles that have none. */
@Composable
private fun <T : Any> Choice(name: String, all: List<T>, chosen: T?, label: (T) -> String = { it.toString() }, choose: (T?) -> Unit) {
    if (all.isEmpty()) return
    var open by remember { mutableStateOf(false) }
    val value = chosen?.let(label)
    OutlinedButton({ open = true }, Modifier.remoteFocus().semantics { contentDescription = "$name: ${value ?: "all"}" }) { Text(value ?: name) }
    if (open) ChoiceDialog(name, listOf("All") + all.map(label), all.indexOf(chosen) + 1, { open = false }) {
        open = false
        choose(if (it == 0) null else all[it - 1])
    }
}

@Composable
private fun Filters(titles: LibraryTitles, start: Boolean) = Column {
    val filter = titles.filter
    val first = remember { FocusRequester() }
    fun show(next: TitleFilter) = titles.show(next)
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf("title" to "Title", "added" to "Recently added", "year" to "Newest", "rating" to "Top rated").forEachIndexed { i, (sort, label) ->
            FilterChip(filter.sort == sort, { show(filter.copy(sort = sort)) }, { Text(label) },
                (if (i == 0) Modifier.focusRequester(first) else Modifier).remoteFocus(start && i == 0))
        }
        FilterChip(filter.unwatched, { show(filter.copy(unwatched = !filter.unwatched)) }, { Text("Unwatched only") }, Modifier.remoteFocus())
    }
    var tries by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(titles, tries) {
        failed = false
        try { titles.loadFilters() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    if (failed) Retry("Could not load the filters.") { tries++ }
    titles.filters?.let { all -> Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        // First, so it stays in sight. It goes away when used, so the remote moves on.
        if (filter.narrowed) TextButton({ if (isTv) first.requestFocus(); show(filter.cleared) }, Modifier.remoteFocus()) { Text("Clear") }
        if (all.kinds.size > 1) Choice("Type", all.kinds, filter.kind, { if (it == "movie") "Movies" else "Series" }) { show(filter.copy(kind = it)) }
        Choice("Genre", all.genres, filter.genre) { show(filter.copy(genre = it)) }
        Choice("Rating", all.ratings, filter.rating) { show(filter.copy(rating = it)) }
        Choice("Year", all.years, filter.year) { show(filter.copy(year = it)) }
        // Phones have the letters down the side.
        if (isTv && filter.sort == "title") Choice("Letter", ('A'..'Z').toList(), filter.from) { show(filter.copy(from = it)) }
    } }
}

/** Loads more of [list] as its end nears. [at] is how far it is. It watches the list instead of
 *  its last item: a remote stops on the last row, with nothing below in sight.
 *  Answers whether loading failed, and how to try again. */
@Composable
internal fun loadAhead(list: Any, at: Any, done: () -> Boolean, scroll: LazyListState, more: suspend () -> Unit): Pair<Boolean, () -> Unit> {
    var tries by remember(list) { mutableIntStateOf(0) }
    var failed by remember(list) { mutableStateOf(false) }
    LaunchedEffect(list, at, tries) {
        failed = false
        if (done()) return@LaunchedEffect
        withFrameNanos { } // The ones that just came have their place now.
        snapshotFlow { scroll.layoutInfo.run { (visibleItemsInfo.lastOrNull()?.index ?: 0) >= totalItemsCount - 3 } }.first { it }
        try { more() }
        catch (e: CancellationException) { throw e }
        catch (_: Exception) { failed = true }
    }
    return failed to { tries++ }
}

internal fun LazyListScope.library(api: Connection, page: Page, titles: LibraryTitles, columns: Int, loading: Pair<Boolean, () -> Unit>, open: (Video) -> Unit) {
    item(key = "filters") { Filters(titles, page.left == null) }
    grid(api, page, titles.videos, columns, open)
    if (!titles.done) item(key = "more") {
        Box(Modifier.fillMaxWidth().height(48.dp), contentAlignment = Alignment.Center) {
            if (loading.first) Retry("Could not load more titles.", loading.second) else LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    } else if (titles.videos.isEmpty()) item {
        val filter = titles.filter
        Text(if (filter.narrowed) "Nothing matches. Try clearing a filter." else if (filter.unwatched) "Everything here is watched." else "No titles here yet.")
    }
}

internal fun LazyListScope.search(api: Connection, page: Page, finder: Finder, columns: Int, openShow: (Show) -> Unit,
                                  openSaid: (TranscriptHit) -> Unit, watch: (Channel) -> Unit, listen: (Station) -> Unit, music: MusicActs?, recent: RecentSearches?, change: (suspend () -> Unit) -> Unit, open: (Video) -> Unit) {
    item(key = "field") {
        val manager = LocalFocusManager.current
        var tries by remember { mutableIntStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) { if (page.left == null) page.field.requestFocus() }
        if (recent != null) Refresh(recent) { recent.load() }
        LaunchedEffect(finder.query, tries) {
            failed = false
            try { finder.settle() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(finder.query, { finder.query = it; page.left = null }, Modifier.fillMaxWidth().focusRequester(page.field).remoteField().remoteFocus(),
                label = { Text("Title, person or something said") }, singleLine = true,
                trailingIcon = if (isTv || finder.query.isEmpty()) null else ({ TextButton({ finder.query = "" }) { Text("Clear") } }),
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { if (isTv) manager.moveFocus(FocusDirection.Down) else manager.clearFocus() }))
            if (failed) Retry("Could not search.") { tries++ }
        }
    }
    val offered = recent?.offered(finder).orEmpty()
    if (offered.isNotEmpty()) item(key = "recent") { Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Recent searches", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
        TextButton({
            // The list goes away, so the remote moves on first.
            if (isTv) page.field.requestFocus()
            change { recent?.forget(null) }
        }, Modifier.remoteFocus()) { Text("Clear all") }
    } }
    items(offered, key = { it.id }) { search -> Row(verticalAlignment = Alignment.CenterVertically) {
        val focus = LocalFocusManager.current
        val keyboard = LocalSoftwareKeyboardController.current
        Text(search.query, Modifier.weight(1f).remoteFocus().clickable {
            // What it finds takes the list's place, and shouldn't be behind the keyboard.
            if (isTv) { page.field.requestFocus(); keyboard?.hide() } else focus.clearFocus()
            finder.query = search.query; page.left = null
        }.padding(horizontal = if (isTv) 6.dp else 0.dp, vertical = 12.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
        TextButton({
            if (isTv && !focus.moveFocus(FocusDirection.Down)) focus.moveFocus(FocusDirection.Up)
            change { recent?.forget(search.id) }
        }, Modifier.remoteFocus().semantics { contentDescription = "Forget ${search.query}" }) { Text("✕") }
    } }
    val results = finder.results ?: return
    if (results.foundNothing && finder.said?.isEmpty() == true) item { Text("No matches for “${finder.answered}”.") }
    grid(api, page, results.items.orEmpty(), columns, open)
    shelf(api, page, "Episodes", results.episodes, open)
    tileShelf(page, "Podcasts", results.podcasts, Show::id, openShow) { show, modifier, click -> ShowTile(api, show, modifier, click) }
    if (music != null) results.music?.let { musicFound(it, music) }
    liveFound(api, page, results, watch, listen)
    results.people.orEmpty().forEach { shelf(api, page, it.name, it.items, open) }
    saidInPodcasts(api, page, finder.said.orEmpty(), openSaid)
}

/** Text the remote can stop on, so a long page scrolls. */
@Composable
internal fun Modifier.remoteStop() = if (isTv) remoteFocus().focusable() else this

/** [signal]: how the profile rated it. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.detail(api: Connection, page: Page, video: Video, signal: String?, watch: (Video) -> Unit, open: (Video) -> Unit,
                                  mark: (played: Boolean?, favorite: Boolean?) -> Unit, remove: (String) -> Unit, rate: (String?) -> Unit) {
    val plays = video.kind in listOf("movie", "episode", "video")
    val edition = video.edition(page.edition, api.keep, api.offline)
    if (video.hasBackdrop) item {
        val image = artwork(api, "items/${video.id}/artwork/backdrop")
        // A full-width picture would fill a TV and push Play off it.
        val shape = if (LocalConfiguration.current.screenWidthDp < 600) Modifier.aspectRatio(16f / 9) else Modifier.height(180.dp)
        Box(Modifier.fillMaxWidth().then(shape).clip(RoundedCornerShape(10.dp)).background(Color(0xff171921))) {
            image?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        }
    }
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        if (video.posterId != null) Poster(api, video, Modifier.width(110.dp))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            page.context?.let { Text(it, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall) }
            Text(video.title, style = MaterialTheme.typography.headlineSmall)
            if (video.facts.isNotEmpty()) Text(video.facts, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (!video.genres.isNullOrEmpty()) Text(video.genres.joinToString(", "), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (plays) FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button({ page.left = null; watch(video) }, Modifier.remoteFocus(page.left == null), enabled = video.available != false) {
                    Text(video.playLabel)
                }
                if (edition != null) video.editions.orEmpty().let { all ->
                    Picker(edition.label, "Edition", all.map { it.label }, all.indexOf(edition)) { page.edition = all[it].fileId }
                }
            }
            page.next?.let { Button({ page.left = "next"; watch(it) }, Modifier.remoteFocus(page.left == "next")) { Text(listOfNotNull("Play", it.episodeLabel).joinToString(" ")) } }
        }
    } }
    val keep = api.keep
    if (keep != null && video.kind in listOf("movie", "episode", "series") && video.available != false) item {
        if (video.kind == "series") NextDownloads(keep, video)
        else DownloadLine(keep, video.id, false, video.keptTitle, page.context.orEmpty(), remove, video = true, edition = edition)
    }
    if (!api.offline && (video.kind == "movie" || video.kind == "episode")) item { FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        val played = video.userState?.played == true
        val favorite = video.userState?.isFavorite == true
        OutlinedButton({ mark(!played, null) }, Modifier.remoteFocus()) { Text(if (played) "Mark unwatched" else "Mark watched") }
        FilterChip(favorite, { mark(null, !favorite) }, { Text(if (favorite) "★ Favourite" else "☆ Favourite") }, Modifier.align(Alignment.CenterVertically).remoteFocus())
    } }
    if (!api.offline && (video.kind == "movie" || video.kind == "series")) item { FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SIGNALS.forEach { (id, label) -> FilterChip(signal == id, { rate(id.takeIf { signal != id }) }, { Text(label) }, Modifier.remoteFocus()) }
    } }
    video.overview?.let { overview -> item { Text(overview, Modifier.remoteStop()) } }
    val pictured = video.children.orEmpty().any { it.wideArtwork != null }
    itemsIndexed(video.children.orEmpty()) { i, child ->
        val back = if (page.left == null) !plays && i == 0 else page.left == child.id
        ChildRow(child, pictured, Modifier.remoteFocus(back), true, { page.left = child.id; open(child) }) { modifier ->
            artwork(api, child.wideArtwork)?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
        }
    }
    if (!video.cast.isNullOrEmpty()) item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Cast", style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            items(video.cast) { person -> Column(Modifier.widthIn(max = 150.dp).remoteStop().padding(4.dp)) {
                Text(person.name, style = MaterialTheme.typography.titleSmall)
                person.characterName?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            } }
        }
    } }
    shelf(api, page, "More like this", page.related, open)
}
