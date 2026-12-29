import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.toComposeImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import parlour.api.Edition
import parlour.api.FilmCollection
import parlour.api.TranscriptHit
import parlour.api.Video
import kotlin.io.encoding.Base64

private val GAP = 14.dp

/** As many covers across as fit at 104 points: three on an iPhone. */
internal fun coverColumns(width: Dp) = ((width + GAP) / (104.dp + GAP)).toInt().coerceAtLeast(2)

/** Pictures shown lately, so scrolling back doesn't load them again: the
 *  server sends artwork without cache headers. Used on the main thread only. */
private val shown = LinkedHashMap<String, ImageBitmap>()

/** At 4 bytes a pixel, 64 MB: about 118 posters, or a few full-size backdrops. */
private const val SHOWN_PIXELS = 16_000_000

/** Podcast artwork comes at the publisher's size, up to 3000 pixels a side. */
private fun org.jetbrains.skia.Image.within(side: Int?): org.jetbrains.skia.Image {
    if (side == null || maxOf(width, height) <= side) return this
    val scale = side.toFloat() / maxOf(width, height)
    val wide = (width * scale).toInt().coerceAtLeast(1)
    val high = (height * scale).toInt().coerceAtLeast(1)
    val small = org.jetbrains.skia.Surface.makeRasterN32Premul(wide, high)
    small.canvas.drawImageRect(this, org.jetbrains.skia.Rect.makeWH(width.toFloat(), height.toFloat()), org.jetbrains.skia.Rect.makeWH(wide.toFloat(), high.toFloat()),
        org.jetbrains.skia.FilterMipmap(org.jetbrains.skia.FilterMode.LINEAR, org.jetbrains.skia.MipmapMode.LINEAR), null, true)
    return small.makeImageSnapshot()
}

/** [side]: the longest side to keep, in pixels. */
@OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
@Composable
internal fun artwork(kind: String, id: String?, side: Int? = null, load: suspend (String) -> String): State<ImageBitmap?> {
    val key = "$kind/$id"
    return key(key) { produceState(shown[key]) {
        if (id != null && value == null) try {
            val bytes = Base64.decode(load(id))
            val picture = withContext(Dispatchers.Default) { org.jetbrains.skia.Image.makeFromEncoded(bytes).within(side).toComposeImageBitmap() }
            shown[key] = picture
            while (shown.values.sumOf { it.width * it.height } > SHOWN_PIXELS) shown.remove(shown.keys.first())
            value = picture
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* The caller shows its own stand-in. */ }
    } }
}

@Composable
private fun Poster(api: Phone, video: Video, modifier: Modifier) {
    val image by artwork("poster", video.posterId, load = api::poster)
    PosterFrame(image, (video.seriesTitle ?: video.title).takeIf { video.posterId == null }, modifier)
}

@Composable
private fun Poster(api: Phone, films: FilmCollection) {
    val image by artwork("collection", films.picture, load = api::artwork)
    PosterFrame(image, films.name.takeIf { films.picture == null }, Modifier.fillMaxWidth())
}

@Composable
private fun Cover(api: Phone, video: Video, enabled: Boolean, modifier: Modifier, open: (Video) -> Unit) {
    // An episode reads as its show first, as on the web.
    val show = video.seriesTitle
    Column(modifier.clickable(enabled = enabled) { open(video) }) {
        Box { Poster(api, video, Modifier.fillMaxWidth()); WatchedMark(video); if (video.available == false) Unavailable() }
        Spacer(Modifier.height(8.dp))
        Text(show ?: video.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(video.tileLine, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A titled row of covers; nothing when it is empty. */
internal fun LazyListScope.shelf(api: Phone, title: String, videos: List<Video>?, enabled: Boolean, open: (Video) -> Unit, all: (() -> Unit)? = null) {
    if (videos.isNullOrEmpty()) return
    item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        RowTitle(title, all)
        TileRow {
            items(videos) { video -> key(video.id) { Cover(api, video, enabled, Modifier.width(POSTER), open) } }
        }
    } }
}

/** A title's wide picture, or its poster cut to that shape. */
@Composable
internal fun WidePicture(api: Phone, video: Video, modifier: Modifier) {
    val wide by artwork("wide", video.wideArtwork, side = 800, load = api::artwork)
    val poster by artwork("poster", video.posterId.takeIf { video.wideArtwork == null }, load = api::poster)
    (wide ?: poster)?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
}

/** A titled row of wide pictures; nothing when it is empty. */
internal fun LazyListScope.wideShelf(api: Phone, title: String, videos: List<Video>?, enabled: Boolean, open: (Video) -> Unit) {
    if (videos.isNullOrEmpty()) return
    item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        RowTitle(title)
        TileRow {
            items(videos, key = { it.id }) { video -> Column(Modifier.width(250.dp).clickable(enabled = enabled) { open(video) }) { WideFace(video) { WidePicture(api, video, it) } } }
        }
    } }
}

private fun LazyListScope.grid(api: Phone, videos: List<Video>, columns: Int, enabled: Boolean, open: (Video) -> Unit) =
    items(videos.chunked(columns)) { row ->
        Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            row.forEach { video -> key(video.id) { Cover(api, video, enabled, Modifier.weight(1f), open) } }
            repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
        }
    }

@Composable
internal fun Retry(message: String, retry: () -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
    Text(message, Modifier.weight(1f), color = MaterialTheme.colorScheme.error)
    TextButton(retry) { Text("Retry") }
}

/** One filter's menu; nothing when it has no value to offer. A single one still
 *  leaves out the titles that have none. */
@Composable
private fun <T : Any> Choice(name: String, all: List<T>, chosen: T?, label: (T) -> String = { it.toString() }, choose: (T?) -> Unit) {
    if (all.isNotEmpty()) Picker(chosen?.let(label) ?: name, listOf("All" to { choose(null) }) + all.map { label(it) to { choose(it) } },
        spoken = "$name: ${chosen?.let(label) ?: "all"}", filters = chosen != null)
}

internal fun LazyListScope.library(api: Phone, titles: LibraryTitles, columns: Int, enabled: Boolean, openFilms: (Long) -> Unit, showLists: () -> Unit, open: (Video) -> Unit) {
    val filter = titles.filter
    item(key = "filters") { Column {
        Views(titles)
        if (titles.view == TitleView.All) {
            ChipRow {
                listOf("title" to "Title", "added" to "Recently added", "year" to "Newest", "rating" to "Top rated").forEach { (sort, label) ->
                    Chip(filter.sort == sort, { titles.show(filter.copy(sort = sort)) }, label)
                }
            }
            ChipRow {
                // First, so it stays in sight.
                if (filter.narrowed) TextButton({ titles.show(filter.cleared) }) { Text("Clear") }
                Chip(filter.unwatched, { titles.show(filter.copy(unwatched = !filter.unwatched)) }, "Unwatched")
                Chip(filter.favorite, { titles.show(filter.copy(favorite = !filter.favorite)) }, "Favourites")
                titles.filters?.let { all ->
                    if (all.kinds.size > 1) Choice("Type", all.kinds, filter.kind, { if (it == "movie") "Movies" else "Series" }) { titles.show(filter.copy(kind = it)) }
                    Choice("Genre", all.genres, filter.genre) { titles.show(filter.copy(genre = it)) }
                    Choice("Rating", all.ratings, filter.rating) { titles.show(filter.copy(rating = it)) }
                    Choice("Year", all.years, filter.year) { titles.show(filter.copy(year = it)) }
                }
            }
        }
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(titles, tries) {
            failed = false
            try { titles.loadFilters() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        if (failed) Retry("Could not load the filters.") { tries++ }
    } }
    if (titles.view == TitleView.Playlists) return showLists()
    if (titles.view == TitleView.Collections) return tileGrid(titles.filters?.collections.orEmpty(), columns) { films, modifier ->
        Tile(films.name, films.counts, enabled, modifier, { openFilms(films.id) }) { Poster(api, films) }
    }
    grid(api, titles.videos, columns, enabled, open)
    if (titles.done) {
        if (titles.videos.isEmpty()) item { Text(filter.nothing) }
    } else item(key = "more") {
        // Composed only near the end of the list, so scrolling asks for the next page.
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(filter, titles.videos.size, tries) {
            failed = false
            try { titles.more() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        // One height for both, so Retry doesn't grow past the end of the screen.
        Box(Modifier.fillMaxWidth().height(48.dp), contentAlignment = Alignment.Center) {
            if (failed) Retry("Could not load more titles.") { tries++ } else LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    }
}

internal fun LazyListScope.search(api: Phone, finder: Finder, columns: Int, enabled: Boolean, open: (Video) -> Unit, openShow: (String) -> Unit, openSaid: (TranscriptHit) -> Unit, openPerson: (String) -> Unit, recent: RecentSearches, change: (suspend () -> Unit) -> Unit, showLive: () -> Unit) {
    item(key = "field") {
        val keyboard = LocalFocusManager.current
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        Refresh(recent) { recent.load() }
        LaunchedEffect(finder.query, tries) {
            failed = false
            try { finder.settle() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(finder.query, { finder.query = it }, Modifier.fillMaxWidth(),
                label = { Text("Title, person or something said") }, singleLine = true,
                trailingIcon = { if (finder.query.isNotEmpty()) TextButton({ finder.query = "" }) { Text("Clear") } },
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { keyboard.clearFocus() }))
            if (failed) Retry("Could not search.") { tries++ }
        }
    }
    val offered = recent.offered(finder)
    if (offered.isNotEmpty()) item(key = "recent") { Row(verticalAlignment = Alignment.CenterVertically) {
        Text("Recent searches", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
        TextButton({ change { recent.forget(null) } }, enabled = enabled) { Text("Clear all") }
    } }
    items(offered, key = { it.id }) { search -> Row(verticalAlignment = Alignment.CenterVertically) {
        val keyboard = LocalFocusManager.current
        Text(search.query, Modifier.weight(1f).clickable { keyboard.clearFocus(); finder.query = search.query }.padding(vertical = 12.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
        TextButton({ change { recent.forget(search.id) } }, Modifier.semantics { contentDescription = "Forget ${search.query}" }, enabled = enabled) { Text("✕") }
    } }
    val results = finder.results ?: return
    if (results.foundNothing && finder.said?.isEmpty() == true) item { Text("No matches for “${finder.answered}”.") }
    grid(api, results.items.orEmpty(), columns, enabled, open)
    shelf(api, "Episodes", results.episodes, enabled, open)
    val shows = results.podcasts.orEmpty()
    if (shows.isNotEmpty()) item { Text("Podcasts", style = MaterialTheme.typography.titleLarge) }
    showGrid(api, shows, columns, enabled, openShow)
    showLive()
    results.people.orEmpty().forEach { shelf(api, it.name, it.items, enabled, open) { openPerson(it.id) } }
    saidInPodcasts(api, finder.said.orEmpty(), enabled, openSaid)
}

internal fun LazyListScope.person(api: Phone, page: PersonPage, columns: Int, enabled: Boolean, open: (Video) -> Unit) {
    item(key = "person") {
        Refresh(page) { page.person = api.person(page.person.id) }
        val photo by artwork("person", page.person.photo, load = api::artwork)
        PictureHead(page.person.name, page.person.counts) { Face(page.person.name, photo) }
    }
    page.person.shelves.forEach { (name, titles) ->
        item { RowTitle(name) }
        grid(api, titles, columns, enabled, open)
    }
}

internal fun LazyListScope.films(api: Phone, page: FilmsPage, columns: Int, enabled: Boolean, open: (Video) -> Unit) {
    item(key = "films") {
        Refresh(page) { page.films = api.films(page.films.id) }
        PictureHead(page.films.name, page.films.counts) { Poster(api, page.films) }
    }
    grid(api, page.films.items.orEmpty(), columns, enabled, open)
}

/** [above]: room for the picture behind the page. */
internal fun LazyListScope.detail(api: Phone, video: Video, above: Dp, edition: Edition?, pick: (String) -> Unit, next: Video?, related: List<Video>?, signal: String?, enabled: Boolean, watch: (Video) -> Unit, open: (Video) -> Unit, openPerson: (String) -> Unit, openFilms: (Long) -> Unit,
                                  mark: (played: Boolean?, favorite: Boolean?) -> Unit, rate: (String?) -> Unit, offline: Boolean, download: @Composable () -> Unit) {
    item(key = "head") { Column(Modifier.padding(top = above)) { TitleHead(video, open.takeUnless { offline }, poster = { Poster(api, video, it) }) } }
    next?.let { item(key = "next") { Button({ watch(it) }, Modifier.fillMaxWidth(), enabled = enabled) { Text(listOfNotNull("Play", it.episodeLabel).joinToString(" ")) } } }
    if (video.kind in listOf("movie", "episode")) item {
        Button({ watch(video) }, Modifier.fillMaxWidth(), enabled = enabled && video.available != false) {
            Text(video.playLabel)
        }
        if (edition != null) Picker(edition.label, video.editions.orEmpty().map { it.label to { pick(it.fileId) } }, "Edition: ${edition.label}", enabled)
    }
    if (!offline) item(key = "acts") { TitleActs(video, signal, enabled, mark, rate) { close ->
        AddDialog(api, video.libraryId!!, video.id, all = "episodes".takeIf { !video.children.isNullOrEmpty() }, close = close)
    } }
    if (video.kind in listOf("movie", "episode", "series") && video.available != false) item { download() }
    video.overview?.let { overview -> item { Text(overview) } }
    val pictured = video.children.orEmpty().any { it.wideArtwork != null }
    items(video.children.orEmpty()) { child -> ChildRow(child, pictured, Modifier, enabled, { open(child) }) { modifier ->
        val still by artwork("wide", child.wideArtwork, side = 480, load = api::artwork)
        still?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
    } }
    tileShelf("Cast", video.cast.orEmpty(), FACE) { person, modifier ->
        val photo by artwork("person", person.photo, load = api::artwork)
        Tile(person.name, person.characterName.orEmpty(), enabled && !offline && person.id != null, modifier, { person.id?.let(openPerson) }) { Face(person.name, photo) }
    }
    // There is nothing more to say of an extra, so it plays at once (D188).
    if (!offline) wideShelf(api, "Extras", video.extras, enabled, watch)
    if (!offline) video.collection?.let { films -> shelf(api, films.name, films.items, enabled, open) { openFilms(films.id) } }
    shelf(api, "More like this", related, enabled, open)
}
