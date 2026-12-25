import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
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
    Box(modifier.aspectRatio(2f / 3).clip(RoundedCornerShape(10.dp))) {
        val poster = image
        if (poster != null) Image(poster, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else {
            val tint = listOf(0xff405465, 0xff654333, 0xff354f49, 0xff564462)[video.id.hashCode().mod(4)]
            Column(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(tint), Color(0xff171921)))).padding(10.dp),
                verticalArrangement = Arrangement.Bottom) {
                Text(video.kind.uppercase(), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                Text(video.seriesTitle ?: video.title, style = MaterialTheme.typography.titleSmall, maxLines = 4, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

@Composable
private fun Cover(api: Phone, video: Video, enabled: Boolean, modifier: Modifier, open: (Video) -> Unit) {
    // An episode reads as its show first, as on the web.
    val show = video.seriesTitle
    val line = if (video.available == false) "Unavailable"
        else if (show != null) video.named
        else video.year?.toString() ?: video.kind.replaceFirstChar { it.uppercase() }
    Column(modifier.clickable(enabled = enabled) { open(video) }) {
        Box { Poster(api, video, Modifier.fillMaxWidth()); WatchedMark(video) }
        Spacer(Modifier.height(8.dp))
        Text(show ?: video.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(line, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** A titled row of covers; nothing when it is empty. */
internal fun LazyListScope.shelf(api: Phone, title: String, videos: List<Video>?, enabled: Boolean, open: (Video) -> Unit) {
    if (videos.isNullOrEmpty()) return
    item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            items(videos) { video -> key(video.id) { Cover(api, video, enabled, Modifier.width(132.dp), open) } }
        }
    } }
}

/** Continue watching, as wide pictures. */
internal fun LazyListScope.wideShelf(api: Phone, title: String, videos: List<Video>?, enabled: Boolean, open: (Video) -> Unit) {
    if (videos.isNullOrEmpty()) return
    item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            items(videos, key = { it.id }) { video -> WideCard(video, Modifier.width(250.dp), enabled, open) { modifier ->
                val wide by artwork("wide", video.wideArtwork, side = 800, load = api::artwork)
                val poster by artwork("poster", video.posterId.takeIf { video.wideArtwork == null }, load = api::poster)
                (wide ?: poster)?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
            } }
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
        spoken = "$name: ${chosen?.let(label) ?: "all"}")
}

internal fun LazyListScope.library(api: Phone, titles: LibraryTitles, columns: Int, enabled: Boolean, open: (Video) -> Unit) {
    val filter = titles.filter
    item(key = "filters") { Column {
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("title" to "Title", "added" to "Recently added", "year" to "Newest", "rating" to "Top rated").forEach { (sort, label) ->
                FilterChip(filter.sort == sort, { titles.show(filter.copy(sort = sort)) }, { Text(label) })
            }
            FilterChip(filter.unwatched, { titles.show(filter.copy(unwatched = !filter.unwatched)) }, { Text("Unwatched only") })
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
        titles.filters?.let { all -> Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // First, so it stays in sight.
            if (filter.narrowed) TextButton({ titles.show(filter.cleared) }) { Text("Clear") }
            if (all.kinds.size > 1) Choice("Type", all.kinds, filter.kind, { if (it == "movie") "Movies" else "Series" }) { titles.show(filter.copy(kind = it)) }
            Choice("Genre", all.genres, filter.genre) { titles.show(filter.copy(genre = it)) }
            Choice("Rating", all.ratings, filter.rating) { titles.show(filter.copy(rating = it)) }
            Choice("Year", all.years, filter.year) { titles.show(filter.copy(year = it)) }
        } }
    } }
    grid(api, titles.videos, columns, enabled, open)
    if (titles.done) {
        if (titles.videos.isEmpty()) item {
            Text(if (filter.narrowed) "Nothing matches. Try clearing a filter." else if (filter.unwatched) "Everything here is watched." else "No titles here yet.")
        }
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

internal fun LazyListScope.search(api: Phone, finder: Finder, columns: Int, enabled: Boolean, open: (Video) -> Unit, openShow: (String) -> Unit, openSaid: (TranscriptHit) -> Unit, recent: RecentSearches, change: (suspend () -> Unit) -> Unit, showLive: () -> Unit) {
    item(key = "field") {
        val focus = remember { FocusRequester() }
        val keyboard = LocalFocusManager.current
        var tries by remember { mutableStateOf(0) }
        var failed by remember { mutableStateOf(false) }
        LaunchedEffect(Unit) { if (finder.query.isEmpty()) focus.requestFocus() }
        Refresh(recent) { recent.load() }
        LaunchedEffect(finder.query, tries) {
            failed = false
            try { finder.settle() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { failed = true }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(finder.query, { finder.query = it }, Modifier.fillMaxWidth().focusRequester(focus),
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
    results.people.orEmpty().forEach { shelf(api, it.name, it.items, enabled, open) }
    saidInPodcasts(api, finder.said.orEmpty(), enabled, openSaid)
}

internal fun LazyListScope.detail(api: Phone, video: Video, edition: Edition?, pick: (String) -> Unit, context: String?, next: Video?, related: List<Video>?, signal: String?, enabled: Boolean, watch: (Video) -> Unit, open: (Video) -> Unit,
                                  mark: (played: Boolean?, favorite: Boolean?) -> Unit, rate: (String?) -> Unit, offline: Boolean, download: @Composable () -> Unit) {
    if (video.hasBackdrop) item {
        val image by artwork("backdrop", video.id, load = api::backdrop)
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9).clip(RoundedCornerShape(10.dp)).background(Color(0xff171921))) {
            image?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        }
    }
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        if (video.posterId != null) Poster(api, video, Modifier.width(110.dp))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            context?.let { Text(it, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleSmall) }
            Text(video.title, style = MaterialTheme.typography.headlineSmall)
            if (video.facts.isNotEmpty()) Text(video.facts, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (!video.genres.isNullOrEmpty()) Text(video.genres.joinToString(", "), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    } }
    next?.let { item(key = "next") { Button({ watch(it) }, Modifier.fillMaxWidth(), enabled = enabled) { Text(listOfNotNull("Play", it.episodeLabel).joinToString(" ")) } } }
    if (video.kind in listOf("movie", "episode")) item {
        Button({ watch(video) }, Modifier.fillMaxWidth(), enabled = enabled && video.available != false) {
            Text(video.playLabel)
        }
        if (edition != null) Picker(edition.label, video.editions.orEmpty().map { it.label to { pick(it.fileId) } }, "Edition: ${edition.label}", enabled)
        val played = video.userState?.played == true
        val favorite = video.userState?.isFavorite == true
        if (!offline) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton({ mark(!played, null) }, enabled = enabled) { Text(if (played) "Mark unwatched" else "Mark watched") }
            FilterChip(favorite, { mark(null, !favorite) }, { Text(if (favorite) "★ Favourite" else "☆ Favourite") }, Modifier.align(Alignment.CenterVertically), enabled = enabled)
        }
    }
    if (video.kind in listOf("movie", "episode", "series") && video.available != false) item { download() }
    if (!offline && (video.kind == "movie" || video.kind == "series")) item { FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        SIGNALS.forEach { (id, label) -> FilterChip(signal == id, { rate(id.takeIf { signal != id }) }, { Text(label) }, enabled = enabled) }
    } }
    video.overview?.let { overview -> item { Text(overview) } }
    val pictured = video.children.orEmpty().any { it.wideArtwork != null }
    items(video.children.orEmpty()) { child -> ChildRow(child, pictured, Modifier, enabled, { open(child) }) { modifier ->
        val still by artwork("wide", child.wideArtwork, side = 480, load = api::artwork)
        still?.let { Image(it, null, modifier, contentScale = ContentScale.Crop) }
    } }
    if (!video.cast.isNullOrEmpty()) item { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Cast", style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) {
            items(video.cast) { person -> Column(Modifier.widthIn(max = 150.dp)) {
                Text(person.name, style = MaterialTheme.typography.titleSmall)
                person.characterName?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            } }
        }
    } }
    shelf(api, "More like this", related, enabled, open)
}
