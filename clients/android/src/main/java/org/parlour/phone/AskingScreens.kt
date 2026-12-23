package org.parlour.phone

import ASK_KINDS
import Asking
import Wish
import androidx.compose.foundation.*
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
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import isBook
import kotlinx.coroutines.CancellationException
import label
import parlour.api.Candidate
import poster
import standing

/** Loads while on screen, again for a new [key], and says why it could not. */
@Composable
private fun Loading(key: Any?, waiting: Boolean, load: suspend () -> Unit) {
    var tries by remember { mutableIntStateOf(0) }
    var failure by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(key, tries) {
        failure = null
        try { load() }
        catch (e: CancellationException) { throw e }
        catch (e: Exception) { failure = message(e, signedIn = true) }
    }
    failure?.let { Retry(it) { tries++ } } ?: if (waiting) LinearProgressIndicator(Modifier.fillMaxWidth()) else Unit
}

@Composable
private fun WorldPoster(api: Connection, title: Candidate, modifier: Modifier) {
    val image = artwork(title.poster, api::picture)
    Box(modifier.aspectRatio(2f / 3).clip(RoundedCornerShape(10.dp)).background(Color(0xff33415d)), contentAlignment = Alignment.Center) {
        if (image != null) Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Text(title.title, Modifier.padding(10.dp), style = MaterialTheme.typography.titleSmall, maxLines = 4, overflow = TextOverflow.Ellipsis)
    }
}

internal fun LazyListScope.discover(api: Connection, page: Page, asking: Asking, open: (Wish) -> Unit) {
    val kind = asking.browsing
    val rows = asking.picks[kind]
    item(key = "discover") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Quiet("Worldwide picks from TMDB. Titles in your library are hidden.")
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { ASK_KINDS.filterNot { it.first.isBook }.forEach { (id, label) ->
            FilterChip(kind == id, { asking.browsing = id }, { Text(label) }, Modifier.remoteFocus(page.left == null && kind == id))
        } }
        Loading(kind, rows == null) { asking.discover(kind) }
    } }
    rows?.forEach { row ->
        tileShelf(page, row.title, row.items, { "${it.providerId}" }, { open(Wish(kind, it, owned = false)) }, "$kind-${row.title}") { title, modifier, click ->
            ShelfCard(modifier, click) {
                WorldPoster(api, title, Modifier.fillMaxWidth())
                Text(title.title, Modifier.padding(top = 6.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                if (kind to title.providerId in asking.sent) Text("Requested ✓", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
                else Quiet(title.year?.toString() ?: "Year unknown")
            }
        }
    }
    if (rows?.isEmpty() == true) item { Text("No new titles in these lists today.") }
}

/** One film or show from TMDB, with the button that asks for it. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.wish(api: Connection, wish: Wish, asking: Asking, openRequests: () -> Unit, change: (suspend () -> Unit) -> Unit) {
    val title = wish.title
    val done = asking.done(wish)
    val nothing = !done && wish.kind == "movie" && wish.owned
    item { Row(horizontalArrangement = Arrangement.spacedBy(GAP)) {
        WorldPoster(api, title, Modifier.width(110.dp))
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(title.title, style = MaterialTheme.typography.headlineSmall)
            Quiet(title.year?.toString() ?: "Year unknown")
            if (wish.owned) Quiet(if (wish.kind == "movie") "In your library" else "Some of it is in your library")
        }
    } }
    // The button that was pressed goes away, so the remote starts on the new one.
    if (done) item(key = "done") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Requested ✓", color = MaterialTheme.colorScheme.primary)
        OutlinedButton(openRequests, Modifier.fillMaxWidth().remoteFocus(true)) { Text("See your requests") }
    } }
    else if (!nothing) item(key = "ask") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (wish.kind == "series") {
            val seasons = wish.seasons
            Loading(wish, seasons == null) { wish.load(api.phone) }
            if (seasons?.isEmpty() == true) Text("No seasons available.")
            if (!seasons.isNullOrEmpty()) {
                Text("Which seasons?", style = MaterialTheme.typography.titleMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { seasons.forEachIndexed { i, season ->
                    FilterChip(season in wish.chosen, { wish.toggle(season) }, { Text("Season $season") }, Modifier.remoteFocus(i == 0))
                } }
            }
        }
        Button({ change { asking.ask(wish) } }, Modifier.fillMaxWidth().remoteFocus(wish.kind == "movie"), enabled = wish.ready) { Text("Request") }
    } }
    // Full width: the remote would go to a shorter text before the button above it.
    title.overview?.let { item { Text(it, if (isTv) Modifier.fillMaxWidth().remoteFocus(nothing).focusable() else Modifier) } }
}

/** [review] opens the web's Requests page, where admins approve; null for everyone else. */
@OptIn(ExperimentalLayoutApi::class)
internal fun LazyListScope.requests(page: Page, asking: Asking, review: (() -> Unit)?, open: (Wish) -> Unit, change: (suspend () -> Unit) -> Unit) {
    item(key = "find") {
        val focus = LocalFocusManager.current
        var booked by remember { mutableStateOf(false) }
        val book = asking.kind.isBook
        fun go() {
            if (!isTv) focus.clearFocus()
            if (asking.query.isNotBlank()) change { booked = false; booked = asking.submit() }
        }
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { ASK_KINDS.forEach { (id, label) ->
                FilterChip(asking.kind == id, { asking.choose(id); booked = false }, { Text(label) }, Modifier.remoteFocus(page.left == null && asking.kind == id))
            } }
            OutlinedTextField(asking.query, { asking.type(it); booked = false }, Modifier.fillMaxWidth().remoteField().remoteFocus(),
                label = { Text(if (book) "Book title and author" else "Search TMDB") }, singleLine = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = if (book) ImeAction.Done else ImeAction.Search),
                keyboardActions = KeyboardActions { go() })
            // Asking for a book empties the field. On a TV the button stays on, or the remote would lose its place.
            Button(::go, Modifier.fillMaxWidth().remoteFocus(), enabled = isTv || asking.query.isNotBlank()) { Text(if (book) "Request book" else "Search") }
            if (book) Quiet("An administrator chooses the release. Books count toward your movie and book limit.")
            if (booked) Text("Requested. An administrator will review it.", color = MaterialTheme.colorScheme.primary)
        }
    }
    asking.found?.let { found ->
        if (found.results.isEmpty()) item { Text("No titles found.") }
        items(found.results, key = { "found-${it.providerId}" }) { title ->
            val owned = title.providerId in found.owned
            val id = "${title.providerId}"
            OutlinedButton({ page.left = id; open(Wish(asking.kind, title, owned)) }, Modifier.fillMaxWidth().remoteFocus(page.left == id), shape = RoundedCornerShape(10.dp)) {
                Text(listOfNotNull(title.title, title.year?.toString()).joinToString(" · "), Modifier.weight(1f))
                if (asking.kind to title.providerId in asking.sent) Text("Requested ✓", style = MaterialTheme.typography.bodySmall)
                else if (owned) Quiet("In your library")
            }
        }
    }
    item(key = "mine") { Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("My requests", Modifier.weight(1f), style = MaterialTheme.typography.titleLarge)
            TextButton({ change { asking.load() } }, Modifier.remoteFocus()) { Text("Refresh") }
        }
        Loading(Unit, asking.requests == null) { asking.load() }
        review?.let { OutlinedButton(it, Modifier.fillMaxWidth()) { Text("Review everyone's requests") } }
        if (asking.requests?.isEmpty() == true) Quiet("No requests yet.")
    } }
    items(asking.requests.orEmpty(), key = { it.id }) { request -> Column(Modifier.fillMaxWidth().remoteStop().padding(if (isTv) 6.dp else 0.dp)) {
        Text(request.label, style = MaterialTheme.typography.titleSmall)
        Text(request.standing, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary)
        request.reason?.let { Quiet(it) }
    } }
}

/** Requests that arrived, on Home until dismissed. */
internal fun LazyListScope.news(asking: Asking, open: () -> Unit, change: (suspend () -> Unit) -> Unit) {
    if (asking.alerts.isEmpty()) return
    item(key = "news") {
        val focus = LocalFocusManager.current
        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(Color(0xff171921)).padding(start = 14.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Available: " + asking.alerts.joinToString { it.label }, Modifier.weight(1f).remoteFocus().clickable(onClick = open).padding(vertical = 14.dp, horizontal = if (isTv) 8.dp else 0.dp))
            // This goes away with the notice, so the remote moves on first.
            TextButton({ if (isTv) focus.moveFocus(FocusDirection.Down); change { asking.dismiss() } }, Modifier.remoteFocus()) { Text("Dismiss") }
        }
    }
}
