package org.parlour.phone

import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.*
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import parlour.api.*

internal val isTv = BuildConfig.FLAVOR == "tv"

@Composable private fun Modifier.remoteField(): Modifier {
    if (!isTv) return this
    val focus = LocalFocusManager.current
    return onPreviewKeyEvent {
        if (it.type != KeyEventType.KeyDown) false else when (it.key) {
            Key.DirectionDown -> focus.moveFocus(FocusDirection.Down)
            Key.DirectionUp -> focus.moveFocus(FocusDirection.Up)
            else -> false
        }
    }
}

@Composable
internal fun Modifier.remoteFocus(initial: Boolean = false): Modifier {
    if (!isTv) return this
    val target = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(initial) { if (initial) target.requestFocus() }
    return focusRequester(target).onFocusChanged { focused = it.hasFocus }
        .border(3.dp, if (focused) Color(0xffefb76b) else Color.Transparent, RoundedCornerShape(10.dp))
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val accounts = Accounts(this)
        setContent { ParlourPhone(accounts) }
    }
}

@Composable
internal fun ParlourPhone(accounts: Accounts) {
    MaterialTheme(colorScheme = darkColorScheme(primary = Color(0xffefb76b),
                background = Color(0xff0b0e14), surface = Color(0xff171c2a))) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Phone(accounts)
        }
    }
}

private data class Page(val title: String, val browse: Browse? = null, val detail: Video? = null,
                        val scroll: LazyListState = LazyListState()) {
    var returnRow: String? = null
    var returnIndex = 0
}

@Composable
private fun Phone(accounts: Accounts) {
    val scope = rememberCoroutineScope()
    var job by remember { mutableStateOf<Job?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var address by remember { mutableStateOf("") }
    var username by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var pin by remember { mutableStateOf("") }
    var api by remember { mutableStateOf<Connection?>(null) }
    var profiles by remember { mutableStateOf<List<Viewer>?>(null) }
    var selected by remember { mutableStateOf<Viewer?>(null) }
    var query by remember { mutableStateOf("") }
    val pages = remember { mutableStateListOf<Page>() }
    var playing by remember { mutableStateOf<Video?>(null) }
    var saved by remember { mutableStateOf(accounts.names()) }
    var admin by remember { mutableStateOf(false) }
    var managing by remember { mutableStateOf<String?>(null) }

    fun request(action: suspend () -> Unit) {
        if (job != null) return
        error = null
        job = scope.launch(start = CoroutineStart.LAZY) {
            try { action() }
            catch (e: CancellationException) { throw e }
            catch (e: Exception) { error = message(e) }
            finally { job = null }
        }
        job?.start()
    }

    fun back() {
        error = null
        pin = ""
        when {
            job != null -> job?.cancel()
            playing != null -> playing = null
            selected != null -> selected = null
            profiles != null -> { profiles = null; password = ""; if (pages.isEmpty()) api = null }
            pages.size > 1 -> pages.removeAt(pages.lastIndex)
            else -> { pages.clear(); api = null; query = ""; saved = accounts.names() }
        }
    }
    fun leavePlayer() {
        playing = null
        request {
            val active = accounts.connect(address)
            api = active
            pages[0] = pages.first().copy(browse = active.read("home"))
        }
    }
    BackHandler(job != null || profiles != null || pages.isNotEmpty()) {
        if (playing != null) leavePlayer() else back()
    }
    playing?.let { video ->
        Watch(accounts, address, video, ::leavePlayer)
        return
    }

    managing?.let { base ->
        Admin(base) { managing = null }
        return
    }

    suspend fun login(viewer: Viewer?): Login {
        val answer = accounts.at(address).read<JsonObject>("auth/devices/sign-in", buildJsonObject {
            put("username", username.trim()); put("password", password); put("label", "Parlour Android")
            viewer?.let { put("profile_id", it.id); if (it.hasPin) put("pin", pin) }
        })
        // Only this first answer names the account's role; the token's says false.
        if (viewer == null) admin = (answer["user"] as? JsonObject)?.get("is_admin")?.jsonPrimitive?.booleanOrNull == true
        return wire.decodeFromJsonElement(answer)
    }
    fun choose(viewer: Viewer) = request {
        val existing = api
        val active = if (existing == null) {
            val signed = accounts.at(address, requireNotNull(login(viewer).token))
            accounts.save(signed, admin)
            address = signed.base
            password = ""
            api = signed
            signed
        } else {
            existing.bytes("profiles/${viewer.id}/select", buildJsonObject { if (viewer.hasPin) put("pin", pin) })
            existing
        }
        pages.clear()
        query = ""
        pin = ""
        pages.add(Page("Home", active.read("home")))
        profiles = null
        selected = null
    }

    val page = pages.lastOrNull()
    val busy = job != null
    Column(Modifier.safeDrawingPadding().imePadding().padding(horizontal = if (isTv) 44.dp else 18.dp,
        vertical = if (isTv) 16.dp else 0.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            if (page != null || profiles != null) TextButton(onClick = { back() }, Modifier.remoteFocus()) { Text("Back") }
            Text("Parlour", color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.headlineMedium,
                modifier = Modifier.weight(1f).padding(vertical = 16.dp))
            if (page != null && profiles == null) TextButton(onClick = { request {
                profiles = api!!.read<List<Viewer>>("profiles")
            } }, Modifier.remoteFocus()) { Text("Profiles") }
        }
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(vertical = 12.dp)) }
        if (profiles != null) {
            LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                item { Heading("Who’s watching?") }
                items(profiles.orEmpty()) { viewer ->
                    OutlinedButton(onClick = {
                        pin = ""; selected = viewer
                        if (!viewer.hasPin) choose(viewer)
                    }, enabled = !busy, modifier = Modifier.fillMaxWidth().remoteFocus(viewer == profiles?.firstOrNull() && !busy)) { Text(viewer.name) }
                    if (selected == viewer && viewer.hasPin) {
                        OutlinedTextField(pin, { pin = it }, Modifier.remoteField().remoteFocus(true), label = { Text("Profile PIN") }, singleLine = true,
                            visualTransformation = PasswordVisualTransformation())
                        Button({ choose(viewer) }, Modifier.remoteFocus(), enabled = !busy && pin.isNotEmpty()) { Text("Continue") }
                    }
                }
            }
        } else if (page == null) {
            Column(Modifier.align(Alignment.CenterHorizontally).widthIn(max = if (isTv) 480.dp else androidx.compose.ui.unit.Dp.Infinity)
                .verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                if (saved.isNotEmpty()) Heading("Your servers")
                saved.forEach { name ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedButton({ request {
                            val active = accounts.connect(name)
                            val viewers = active.read<List<Viewer>>("profiles")
                            address = name; api = active; profiles = viewers; password = ""; admin = accounts.admin(name)
                        } }, Modifier.weight(1f).remoteFocus(name == saved.first()), enabled = !busy) { Text(name.removePrefix("https://")) }
                        TextButton({ accounts.forget(name); if (!isTv) forgetAdmin(); saved = accounts.names() }, Modifier.remoteFocus(), enabled = !busy) { Text("Forget") }
                    }
                }
                Heading("Connect to a server")
                OutlinedTextField(address, { address = it }, Modifier.fillMaxWidth().remoteField().remoteFocus(saved.isEmpty()), enabled = !busy,
                    label = { Text("Server URL") }, placeholder = { Text("https://media.example.com") }, singleLine = true)
                OutlinedTextField(username, { username = it }, Modifier.fillMaxWidth().remoteField(), enabled = !busy,
                    label = { Text("Username") }, singleLine = true)
                OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth().remoteField(), enabled = !busy,
                    label = { Text("Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                Button({ request { profiles = requireNotNull(login(null).profiles) } }, Modifier.fillMaxWidth().remoteFocus(),
                    enabled = !busy && address.isNotBlank() && username.isNotBlank() && password.isNotEmpty()) { Text("Sign in") }
            }
        } else {
            val active = requireNotNull(api)
            fun open(video: Video, index: Int, row: String? = null) = request {
                val detail = active.read<Video>("items/${video.id}")
                page.returnRow = row
                page.returnIndex = index
                pages.add(Page(video.title, detail = detail))
            }
            key(page.scroll) { LazyColumn(state = page.scroll, verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 32.dp)) {
                if (pages.size == 1) item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedTextField(query, { query = it }, Modifier.weight(1f).remoteField(), label = { Text("Movies and series") }, singleLine = true)
                        TextButton({ val term = query.trim(); request {
                            pages.add(Page("Results for “$term”", active.read("search?q=${Uri.encode(term)}")))
                        } }, Modifier.remoteFocus(), enabled = !busy && query.trim().length >= 2) { Text("Search") }
                    }
                }
                item { Heading(page.title) }
                page.browse?.let { data ->
                    val libraries = data.libraries?.filter { it.kind == "movies" || it.kind == "shows" }
                    if (!libraries.isNullOrEmpty()) item {
                        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            items(libraries) { lib ->
                                OutlinedButton({ request {
                                    val videos = active.read<List<Video>>("libraries/${lib.id}/items")
                                    pages.add(Page(lib.name, Browse(items = videos)))
                                } }, Modifier.remoteFocus(page.returnRow == null && lib == libraries.first())) { Text(lib.name) }
                            }
                        }
                    }
                    val rows = listOf("Continue watching" to data.continueWatching, "Next up" to data.nextUp,
                        "Recently added" to data.recentlyAdded)
                    rows.forEach { (label, videos) ->
                        if (!videos.isNullOrEmpty()) item {
                            Text(label, style = MaterialTheme.typography.titleLarge)
                            val selectedIndex = if (page.returnRow == label) page.returnIndex else -1
                            LazyRow(state = rememberLazyListState(selectedIndex.coerceAtLeast(0)),
                                horizontalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(vertical = 6.dp)) {
                                itemsIndexed(videos) { i, video ->
                                    Tile(active, video, true, i == selectedIndex) { open(video, i, label) }
                                }
                            }
                        }
                    }
                    if (libraries.isNullOrEmpty() && data.items.isNullOrEmpty() && rows.all { it.second.isNullOrEmpty() }) {
                        item { Text("No titles found.") }
                    }
                    itemsIndexed(data.items.orEmpty()) { i, video ->
                        Tile(active, video, initial = i == page.returnIndex) { open(video, i) }
                    }
                }
                // The web's admin pages need a touch screen.
                if (pages.size == 1 && admin && !isTv) item {
                    OutlinedButton({ managing = active.base }, Modifier.fillMaxWidth(), enabled = !busy) { Text("Server admin") }
                }
                page.detail?.let { detail ->
                    item {
                        Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            Poster(active, detail, 110)
                            Column {
                                Text(listOfNotNull(detail.kind.replaceFirstChar { it.uppercase() }, detail.year).joinToString(" · "))
                                if (detail.kind in listOf("movie", "episode", "video")) {
                                    Button({ playing = detail }, Modifier.remoteFocus(true), enabled = !busy && detail.available != false) {
                                        Text(if (detail.available == false) "Unavailable" else "Play")
                                    }
                                }
                            }
                        }
                    }
                    detail.overview?.let { item { Text(it) } }
                    itemsIndexed(detail.children.orEmpty()) { i, child ->
                        Tile(active, child, initial = i == page.returnIndex) { open(child, i) }
                    }
                }
            } }
        }
    }
}

@Composable private fun Heading(text: String) = Text(text, style = MaterialTheme.typography.headlineSmall)

@Composable private fun Tile(api: Connection, video: Video, vertical: Boolean = false, initial: Boolean = false, click: () -> Unit) {
    val title = listOfNotNull(video.seriesTitle, video.title).joinToString(" · ")
    if (vertical) ShelfCard(Modifier.remoteFocus(initial), click) {
        Poster(api, video, 126)
        Text(title, Modifier.padding(top = 6.dp), maxLines = 2)
    } else Row(Modifier.fillMaxWidth().remoteFocus(initial).clickable(onClick = click), verticalAlignment = Alignment.CenterVertically) {
        Poster(api, video, 60)
        Column(Modifier.padding(start = 14.dp)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            Text(listOfNotNull(video.kind, video.year).joinToString(" · "), color = MaterialTheme.colorScheme.primary)
        }
    }
}

@Composable private fun Poster(api: Connection, video: Video, width: Int) {
    val image by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, api, video.id) {
        value = null
        if (video.hasPoster == true) try {
            val bytes = api.bytes("items/${video.id}/artwork/poster?v=w300")
            value = withContext(Dispatchers.Default) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap() }
        } catch (_: java.io.IOException) { /* Keep the title initial. */ }
        catch (_: HttpFailure) { /* Artwork is optional. */ }
    }
    Box(Modifier.width(width.dp).aspectRatio(2f / 3).clip(RoundedCornerShape(10.dp))
        .background(MaterialTheme.colorScheme.surface), contentAlignment = Alignment.Center) {
        image?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
            ?: Text(video.title.take(1), style = MaterialTheme.typography.headlineLarge, color = MaterialTheme.colorScheme.primary)
    }
}
