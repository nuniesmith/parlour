import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import parlour.api.*

private val GAP = 14.dp

/** Loads while on screen, again for a new [key], and says why it could not. */
@Composable
private fun Loading(key: Any?, waiting: Boolean, load: suspend () -> Unit) {
    var tries by remember { mutableStateOf(0) }
    var failure by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(key, tries) {
        failure = null
        try { load() }
        catch (e: CancellationException) { throw e }
        catch (e: TransportError) { failure = e.message }
        catch (_: Exception) { failure = "Unexpected reply. Check the Parlour server version." }
    }
    failure?.let { Retry(it) { tries++ } } ?: if (waiting) LinearProgressIndicator(Modifier.fillMaxWidth()) else Unit
}

/** [picture] loads an address outside the server, without the sign-in. */
@Composable
private fun WorldPoster(title: Candidate, picture: suspend (String) -> String, modifier: Modifier) {
    val image by artwork("tmdb", title.poster, load = picture)
    Box(modifier.aspectRatio(2f / 3).clip(RoundedCornerShape(10.dp)).background(Color(0xff33415d)), contentAlignment = Alignment.Center) {
        image?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
            ?: Text(title.title, Modifier.padding(10.dp), style = MaterialTheme.typography.titleSmall, maxLines = 4, overflow = TextOverflow.Ellipsis)
    }
}

internal fun LazyListScope.discover(asking: Asking, picture: suspend (String) -> String, enabled: Boolean, open: (Wish) -> Unit) {
    val kind = asking.browsing
    val rows = asking.picks[kind]
    item(key = "discover") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Quiet("Worldwide picks from TMDB. Titles in your library are hidden.")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { ASK_KINDS.filterNot { it.first.isBook }.forEach { (id, label) ->
            FilterChip(kind == id, { asking.browsing = id }, { Text(label) })
        } }
        Loading(kind, rows == null) { asking.discover(kind) }
    } }
    rows?.forEach { row -> item(key = "$kind-${row.title}") { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(row.title, style = MaterialTheme.typography.titleLarge)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(GAP)) { items(row.items, key = { it.providerId }) { title ->
            Column(Modifier.width(132.dp).clickable(enabled = enabled) { open(Wish(kind, title, owned = false)) }) {
                WorldPoster(title, picture, Modifier.fillMaxWidth())
                Spacer(Modifier.height(8.dp))
                Text(title.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (kind to title.providerId in asking.sent) Text("Requested ✓", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
                else Quiet(title.year?.toString() ?: "Year unknown")
            }
        } }
    } } }
    if (rows?.isEmpty() == true) item { Text("No new titles in these lists today.") }
}

/** One film or show from TMDB, with the button that asks for it. */
internal fun LazyListScope.wish(api: Phone, wish: Wish, asking: Asking, picture: suspend (String) -> String, enabled: Boolean,
                                openRequests: () -> Unit, change: (suspend () -> Unit) -> Unit) {
    val title = wish.title
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        WorldPoster(title, picture, Modifier.width(110.dp))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(title.title, style = MaterialTheme.typography.headlineSmall)
            Quiet(title.year?.toString() ?: "Year unknown")
            if (wish.owned) Quiet(if (wish.kind == "movie") "In your library" else "Some of it is in your library")
        }
    } }
    if (asking.done(wish)) item { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Requested ✓", color = MaterialTheme.colorScheme.primary)
        OutlinedButton(openRequests, Modifier.fillMaxWidth(), enabled = enabled) { Text("See your requests") }
    } }
    else if (wish.kind == "movie" && wish.owned) Unit
    else item(key = "ask") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (wish.kind == "series") {
            val seasons = wish.seasons
            Loading(wish, seasons == null) { wish.load(api) }
            if (seasons?.isEmpty() == true) Text("No seasons available.")
            if (!seasons.isNullOrEmpty()) {
                Text("Which seasons?", style = MaterialTheme.typography.titleMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { seasons.forEach { season ->
                    FilterChip(season in wish.chosen, { wish.toggle(season) }, { Text("Season $season") }, enabled = enabled)
                } }
            }
        }
        Button({ change { asking.ask(wish) } }, Modifier.fillMaxWidth(), enabled = enabled && wish.ready) { Text("Request") }
    } }
    title.overview?.let { item { Text(it) } }
}

/** [review] opens the web's Requests page, where admins approve; null for everyone else. */
internal fun LazyListScope.requests(asking: Asking, enabled: Boolean, review: (() -> Unit)?, open: (Wish) -> Unit, change: (suspend () -> Unit) -> Unit) {
    item(key = "find") {
        val focus = LocalFocusManager.current
        var booked by remember { mutableStateOf(false) }
        val book = asking.kind.isBook
        fun go() {
            focus.clearFocus()
            if (enabled && asking.query.isNotBlank()) change { booked = false; booked = asking.submit() }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { ASK_KINDS.forEach { (id, label) ->
                FilterChip(asking.kind == id, { asking.choose(id); booked = false }, { Text(label) }, enabled = enabled)
            } }
            OutlinedTextField(asking.query, { asking.type(it); booked = false }, Modifier.fillMaxWidth(),
                label = { Text(if (book) "Book title and author" else "Search TMDB") }, singleLine = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = if (book) ImeAction.Done else ImeAction.Search),
                keyboardActions = KeyboardActions { go() })
            Button(::go, Modifier.fillMaxWidth(), enabled = enabled && asking.query.isNotBlank()) { Text(if (book) "Request book" else "Search") }
            if (book) Quiet("An administrator chooses the release. Books count toward your movie and book limit.")
            if (booked) Text("Requested. An administrator will review it.", color = MaterialTheme.colorScheme.primary)
        }
    }
    asking.found?.let { found ->
        if (found.results.isEmpty()) item { Text("No titles found.") }
        items(found.results, key = { "found-${it.providerId}" }) { title ->
            val owned = title.providerId in found.owned
            OutlinedButton({ open(Wish(asking.kind, title, owned)) }, Modifier.fillMaxWidth(), enabled = enabled, shape = RoundedCornerShape(10.dp)) {
                Text(listOfNotNull(title.title, title.year?.toString()).joinToString(" · "), Modifier.weight(1f))
                if (asking.kind to title.providerId in asking.sent) Text("Requested ✓", style = MaterialTheme.typography.bodySmall)
                else if (owned) Quiet("In your library")
            }
        }
    }
    item(key = "mine") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("My requests", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            TextButton({ change { asking.load() } }, enabled = enabled) { Text("Refresh") }
        }
        Loading(Unit, asking.requests == null) { asking.load() }
        review?.let { OutlinedButton(it, Modifier.fillMaxWidth(), enabled = enabled) { Text("Review everyone's requests") } }
        if (asking.requests?.isEmpty() == true) Quiet("No requests yet.")
    } }
    items(asking.requests.orEmpty(), key = { it.id }) { request -> Column(Modifier.fillMaxWidth()) {
        Text(request.label, style = MaterialTheme.typography.titleSmall)
        Text(request.standing, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
        request.reason?.let { Quiet(it) }
    } }
}

/** Requests that arrived, on Home until dismissed. */
internal fun LazyListScope.news(asking: Asking, enabled: Boolean, open: () -> Unit, change: (suspend () -> Unit) -> Unit) {
    if (asking.alerts.isEmpty()) return
    item(key = "news") { Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0xff171921)).padding(start = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("Available: " + asking.alerts.joinToString { it.label }, Modifier.weight(1f).clickable(enabled = enabled, onClick = open).padding(vertical = 14.dp))
        TextButton({ change { asking.dismiss() } }, enabled = enabled) { Text("Dismiss") }
    } }
}
