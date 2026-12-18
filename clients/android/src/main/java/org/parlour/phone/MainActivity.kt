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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import kotlinx.serialization.json.*
import parlour.api.*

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
                        val scroll: LazyListState = LazyListState())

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

    suspend fun login(viewer: Viewer?) = accounts.at(address).read<Login>("auth/devices/sign-in", buildJsonObject {
        put("username", username.trim()); put("password", password); put("label", "Parlour Android")
        viewer?.let { put("profile_id", it.id); if (it.hasPin) put("pin", pin) }
    })
    fun choose(viewer: Viewer) = request {
        val existing = api
        val active = if (existing == null) {
            val signed = accounts.at(address, requireNotNull(login(viewer).token))
            accounts.save(signed)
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
    Column(Modifier.safeDrawingPadding().imePadding().padding(horizontal = 18.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            if (page != null || profiles != null) TextButton(onClick = { back() }) { Text("Back") }
            Text("Parlour", color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.headlineMedium,
                modifier = Modifier.weight(1f).padding(vertical = 16.dp))
            if (page != null && profiles == null) TextButton(onClick = { request {
                profiles = api!!.read<List<Viewer>>("profiles")
            } }) { Text("Profiles") }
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
                    }, enabled = !busy, modifier = Modifier.fillMaxWidth()) { Text(viewer.name) }
                    if (selected == viewer && viewer.hasPin) {
                        OutlinedTextField(pin, { pin = it }, label = { Text("Profile PIN") }, singleLine = true,
                            visualTransformation = PasswordVisualTransformation())
                        Button({ choose(viewer) }, enabled = !busy && pin.isNotEmpty()) { Text("Continue") }
                    }
                }
            }
        } else if (page == null) {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                if (saved.isNotEmpty()) Heading("Your servers")
                saved.forEach { name ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedButton({ request {
                            val active = accounts.connect(name)
                            val viewers = active.read<List<Viewer>>("profiles")
                            address = name; api = active; profiles = viewers; password = ""
                        } }, Modifier.weight(1f), enabled = !busy) { Text(name.removePrefix("https://")) }
                        TextButton({ accounts.forget(name); saved = accounts.names() }, enabled = !busy) { Text("Forget") }
                    }
                }
                Heading("Connect to a server")
                OutlinedTextField(address, { address = it }, Modifier.fillMaxWidth(), enabled = !busy,
                    label = { Text("Server URL") }, placeholder = { Text("https://media.example.com") }, singleLine = true)
                OutlinedTextField(username, { username = it }, Modifier.fillMaxWidth(), enabled = !busy,
                    label = { Text("Username") }, singleLine = true)
                OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth(), enabled = !busy,
                    label = { Text("Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation())
                Button({ request { profiles = requireNotNull(login(null).profiles) } }, Modifier.fillMaxWidth(),
                    enabled = !busy && address.isNotBlank() && username.isNotBlank() && password.isNotEmpty()) { Text("Sign in") }
            }
        } else {
            val active = requireNotNull(api)
            fun open(video: Video) = request { pages.add(Page(video.title, detail = active.read("items/${video.id}"))) }
            LazyColumn(state = page.scroll, verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 32.dp)) {
                if (pages.size == 1) item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        OutlinedTextField(query, { query = it }, Modifier.weight(1f), label = { Text("Movies and series") }, singleLine = true)
                        TextButton({ val term = query.trim(); request {
                            pages.add(Page("Results for “$term”", active.read("search?q=${Uri.encode(term)}")))
                        } }, enabled = !busy && query.trim().length >= 2) { Text("Search") }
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
                                } }) { Text(lib.name) }
                            }
                        }
                    }
                    listOf("Continue watching" to data.continueWatching, "Next up" to data.nextUp,
                        "Recently added" to data.recentlyAdded).forEach { (label, videos) ->
                        if (!videos.isNullOrEmpty()) item {
                            Text(label, style = MaterialTheme.typography.titleLarge)
                            LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                items(videos) { video -> Tile(active, video, true) { open(video) } }
                            }
                        }
                    }
                    if (data.items?.isEmpty() == true || libraries?.isEmpty() == true) item { Text("No titles found.") }
                    items(data.items.orEmpty()) { video -> Tile(active, video) { open(video) } }
                }
                page.detail?.let { detail ->
                    item {
                        Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            Poster(active, detail, 110)
                            Column {
                                Text(listOfNotNull(detail.kind.replaceFirstChar { it.uppercase() }, detail.year).joinToString(" · "))
                                if (detail.kind in listOf("movie", "episode", "video")) {
                                    Button({ playing = detail }, enabled = !busy && detail.available != false) {
                                        Text(if (detail.available == false) "Unavailable" else "Play")
                                    }
                                }
                            }
                        }
                    }
                    detail.overview?.let { item { Text(it) } }
                    items(detail.children.orEmpty()) { child -> Tile(active, child) { open(child) } }
                }
            }
        }
    }
}

@Composable private fun Heading(text: String) = Text(text, style = MaterialTheme.typography.headlineSmall)

@Composable private fun Tile(api: Connection, video: Video, vertical: Boolean = false, click: () -> Unit) {
    val title = listOfNotNull(video.seriesTitle, video.title).joinToString(" · ")
    if (vertical) Column(Modifier.width(126.dp).clickable(onClick = click)) {
        Poster(api, video, 126)
        Text(title, Modifier.padding(top = 6.dp), maxLines = 2)
    } else Row(Modifier.fillMaxWidth().clickable(onClick = click), verticalAlignment = Alignment.CenterVertically) {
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
