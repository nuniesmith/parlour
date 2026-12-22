import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.toComposeImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import kotlin.io.encoding.Base64
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.ComposeUIViewController
import kotlinx.coroutines.*
import parlour.api.Browse
import parlour.api.Viewer
import parlour.api.Video
import parlour.api.Plan
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.coroutines.resume

interface Transport {
    fun send(origin: String, path: String, body: String?, token: String?, done: (String?, String?) -> Unit)
    fun entries(): List<String>
    fun load(address: String): String?
    fun store(address: String, record: String?): Boolean
    fun play(origin: String, plan: Plan, report: (Long, Boolean, Boolean) -> Unit)
    /** Opens the web admin over the app (D120). */
    fun admin(origin: String)
    /** Closes the open player, which then reports its stop. */
    fun close()
}

private suspend fun Transport.call(origin: String, path: String, body: String? = null, token: String? = null) =
    suspendCancellableCoroutine<String> { continuation ->
        send(origin, path, body, token) { data, message ->
            if (continuation.isActive) {
                if (data != null) continuation.resume(data)
                else if (message == STOPPED_BY_ADMIN) continuation.resumeWith(Result.failure(StoppedByAdmin()))
                else continuation.resumeWith(Result.failure(TransportError(message.orEmpty())))
            }
        }
    }

private data class Page(val title: String, val videos: List<Video>, val detail: Video? = null)

@OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)
@Composable
private fun Cover(api: Phone, video: Video, enabled: Boolean, open: () -> Unit) {
    val image by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, api, video.id, video.hasPoster) {
        value = null
        if (video.hasPoster == true) try {
            val bytes = Base64.decode(api.poster(video.id))
            value = withContext(Dispatchers.Default) { org.jetbrains.skia.Image.makeFromEncoded(bytes).toComposeImageBitmap() }
        } catch (e: CancellationException) { throw e }
        catch (_: Exception) { /* Keep the title cover when artwork is unavailable. */ }
    }
    Column(Modifier.width(132.dp).clickable(enabled = enabled, onClick = open)) {
        Box(Modifier.fillMaxWidth().aspectRatio(2f / 3).clip(RoundedCornerShape(10.dp))) {
            val poster = image
            if (poster != null) Image(poster, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            else {
                val tint = listOf(0xff405465, 0xff654333, 0xff354f49, 0xff564462)[video.id.hashCode().mod(4)]
                Column(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(tint), Color(0xff171921)))).padding(12.dp),
                    verticalArrangement = Arrangement.Bottom) {
                    Text(video.kind.uppercase(), style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                    Text(video.seriesTitle ?: video.title, style = MaterialTheme.typography.titleMedium, maxLines = 4, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Text(video.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(video.seriesTitle ?: video.year?.toString() ?: video.kind.replaceFirstChar { it.uppercase() },
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

fun phoneController(transport: Transport) = ComposeUIViewController {
    val scope = rememberCoroutineScope()
    var origin by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var pin by remember { mutableStateOf("") }
    var profiles by remember { mutableStateOf<List<Viewer>?>(null) }
    var selected by remember { mutableStateOf<Viewer?>(null) }
    var home by remember { mutableStateOf<Browse?>(null) }
    var signed by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var entries by remember { mutableStateOf(transport.entries()) }
    var restored by remember { mutableStateOf(false) }
    var phone by remember { mutableStateOf<Phone?>(null) }
    val pages = remember { mutableStateListOf<Page>() }
    fun connect(address: String) = Phone { path, body, token -> transport.call(address, path, body, token) }
    fun run(block: suspend () -> Unit) {
        if (busy) return
        busy = true
        error = ""
        scope.launch {
            try { block() }
            catch (e: CancellationException) { throw e }
            catch (e: TransportError) { error = e.message.orEmpty() }
            catch (_: Exception) { error = "Unexpected reply. Check the Parlour server version." }
            finally { busy = false }
        }
    }
    suspend fun enter(viewer: Viewer) {
        val api = phone!!
        if (restored) api.select(viewer, pin) else api.signIn(name, password, viewer, pin)
        signed = true; password = ""; pin = ""
        if (!restored) {
            try {
                if (!transport.store(origin, api.save())) error = "Could not save sign-in."
                entries = transport.entries()
            } catch (e: CancellationException) { throw e }
            catch (_: Exception) { error = "Signed in for this session only." }
        }
        home = api.home()
    }
    suspend fun choose(viewers: List<Viewer>) {
        require(viewers.isNotEmpty())
        val only = viewers.automaticViewer()
        if (only == null) profiles = viewers else enter(only)
    }
    fun open(video: Video) = run {
        val detail = phone!!.detail(video.id)
        pages.add(Page(detail.title, detail.children.orEmpty(), detail))
    }
    fun watch(video: Video) = run {
        val api = phone!!
        val plan = api.plan(video.id)
        val reports = PlaybackReports(api, plan)
        val order = Mutex()
        suspendCancellableCoroutine<Unit> { finished ->
            transport.play(origin, plan) { position, stopped, failed ->
                scope.launch {
                    order.withLock {
                        if (!finished.isActive) return@withLock
                        var admin = false
                        try { admin = reports.event(position, stopped, failed) }
                        catch (e: CancellationException) { throw e }
                        catch (_: Exception) { error = "Could not save playback progress." }
                        if (admin) {
                            error = "Playback was stopped by an administrator."
                            if (!stopped) transport.close()
                        }
                        if (stopped && finished.isActive) {
                            if (failed && !admin) error = "Playback failed. Check the connection and try again."
                            finished.resume(Unit)
                        }
                    }
                }
            }
        }
        home = api.home()
    }
    val amber = Color(0xffedb266)
    MaterialTheme(colorScheme = darkColorScheme(primary = amber, background = Color(0xff0b0e14))) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            LazyColumn(Modifier.safeContentPadding().imePadding().padding(horizontal = 22.dp),
                contentPadding = PaddingValues(vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                item { Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Text("Parlour", color = amber, style = MaterialTheme.typography.headlineMedium)
                    if (signed && pages.isEmpty()) TextButton(onClick = { run { home = phone!!.home() } }, enabled = !busy) { Text("Refresh") }
                } }
                if (busy) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
                if (error.isNotEmpty()) item { Text(error, color = MaterialTheme.colorScheme.error) }
                when {
                    pages.isNotEmpty() -> {
                        val page = pages.last()
                        item { TextButton({ pages.removeAt(pages.lastIndex); error = "" }, enabled = !busy) { Text("Back") } }
                        item { Text(page.title, style = MaterialTheme.typography.headlineMedium) }
                        page.detail?.let { video ->
                            if (video.kind in listOf("movie", "episode")) item {
                                Button({ watch(video) }, Modifier.fillMaxWidth(), enabled = !busy && video.available != false) {
                                    Text(if (video.available == false) "Unavailable" else "Play")
                                }
                            }
                            video.overview?.let { overview -> item { Text(overview) } }
                        }
                        if (page.videos.isEmpty() && page.detail == null) item { Text("No titles here yet.") }
                        items(page.videos) { video ->
                            OutlinedButton({ open(video) }, Modifier.fillMaxWidth(), enabled = !busy) { Text(video.title) }
                        }
                    }
                    signed -> {
                        home?.let { data ->
                            val libraries = data.libraries.orEmpty().filter { it.kind in listOf("movies", "shows") }
                            if (libraries.isNotEmpty()) item { LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                items(libraries) { library ->
                                    FilledTonalButton({ run { pages.add(Page(library.name, phone!!.library(library.id))) } }, enabled = !busy) { Text(library.name) }
                                }
                            } }
                            val rows = listOf("Continue watching" to data.continueWatching, "Next up" to data.nextUp, "Recently added" to data.recentlyAdded)
                            if (rows.all { it.second.isNullOrEmpty() }) item { Text("No videos on Home yet.") }
                            rows.forEach { (title, videos) ->
                                if (!videos.isNullOrEmpty()) {
                                    item(key = title) { Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                                        Text(title, style = MaterialTheme.typography.titleLarge)
                                        LazyRow(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                            items(videos) { video -> key(video.id) { Cover(phone!!, video, !busy) { open(video) } } }
                                        }
                                    } }
                                }
                            }
                        }
                        if (phone?.admin == true) item { OutlinedButton({ transport.admin(origin) }, Modifier.fillMaxWidth(), enabled = !busy) { Text("Server admin") } }
                        item { TextButton(enabled = !busy, onClick = {
                            origin = ""; signed = false; home = null; profiles = null; selected = null; error = ""; phone = null; restored = false
                        }) { Text("Disconnect") } }
                    }
                    profiles != null -> {
                        item { Text("Who’s watching?", style = MaterialTheme.typography.headlineLarge) }
                        items(profiles.orEmpty()) { viewer ->
                            OutlinedButton({ selected = viewer; pin = "" }, Modifier.fillMaxWidth(), enabled = !busy) {
                                Text(if (viewer == selected) "✓ ${viewer.name}" else viewer.name)
                            }
                        }
                        selected?.let { viewer ->
                            if (viewer.hasPin) item { OutlinedTextField(pin, { pin = it }, Modifier.fillMaxWidth(), enabled = !busy,
                                label = { Text("Profile PIN") }, singleLine = true, visualTransformation = PasswordVisualTransformation()) }
                            item { Button({ run {
                                enter(viewer)
                            } }, Modifier.fillMaxWidth(), enabled = !busy && (!viewer.hasPin || pin.isNotEmpty())) { Text("Continue") } }
                        }
                        item { TextButton({ profiles = null; selected = null; pin = ""; password = ""; error = ""; restored = false; phone = null }, enabled = !busy) { Text("Back") } }
                    }
                    else -> {
                        item { Text("Sign in", style = MaterialTheme.typography.headlineLarge) }
                        item { OutlinedTextField(origin, { origin = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Server address") }, placeholder = { Text("https://media.example.org") }, singleLine = true) }
                        item { OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Username") }, singleLine = true) }
                        item { OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation()) }
                        item { Button({ run {
                            origin = phoneOrigin(origin)
                            val api = connect(origin)
                            phone = api; restored = false
                            choose(api.signIn(name, password))
                        } }, Modifier.fillMaxWidth(), enabled = !busy && origin.isNotBlank() && name.isNotBlank() && password.isNotEmpty()) { Text("Continue") } }
                        if (entries.isNotEmpty()) item { Text("Saved servers", color = amber) }
                        items(entries) { address ->
                            Row {
                                TextButton({ run {
                                    val record = transport.load(address) ?: throw TransportError("Saved sign-in unavailable.")
                                    val active = resolvePhone(address, record) { transport.call(it, "server/identity") }
                                        ?: throw TransportError("No matching server is reachable.")
                                    val api = connect(active)
                                    val viewers = api.restore(record)
                                    password = ""; origin = active; phone = api; restored = true
                                    choose(viewers)
                                } }, Modifier.weight(1f), enabled = !busy) { Text(address) }
                                TextButton({
                                    if (!transport.store(address, null)) error = "Could not remove this sign-in."
                                    entries = transport.entries()
                                }, enabled = !busy) { Text("Forget") }
                            }
                        }
                    }
                }
            }
        }
    }
}

private class TransportError(message: String) : Exception(message)

/** What `App.swift` answers for a 409 on a playback report (R21-04). */
private const val STOPPED_BY_ADMIN = "stopped-by-admin"
