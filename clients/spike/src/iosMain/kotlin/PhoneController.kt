import androidx.compose.foundation.layout.*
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
import kotlin.coroutines.resume

interface Transport {
    fun send(origin: String, path: String, body: String?, token: String?, done: (String?, String?) -> Unit)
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
    val phone = remember(origin) {
        Phone { path, body, token ->
            suspendCancellableCoroutine { continuation ->
                transport.send(origin.trim(), path, body, token) { data, message ->
                    if (continuation.isActive) {
                        if (data != null) continuation.resume(data)
                        else continuation.resumeWith(Result.failure(TransportError(message.orEmpty())))
                    }
                }
            }
        }
    }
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
    val amber = Color(0xffedb266)
    MaterialTheme(colorScheme = darkColorScheme(primary = amber, background = Color(0xff0b0e14))) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            LazyColumn(Modifier.safeContentPadding().imePadding().padding(horizontal = 22.dp),
                contentPadding = PaddingValues(vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                item { Text("Parlour", color = amber, style = MaterialTheme.typography.headlineMedium) }
                if (busy) item { LinearProgressIndicator(Modifier.fillMaxWidth()) }
                if (error.isNotEmpty()) item { Text(error, color = MaterialTheme.colorScheme.error) }
                when {
                    signed -> {
                        item { Text("Home", style = MaterialTheme.typography.headlineLarge) }
                        item { TextButton(onClick = { run { home = phone.home() } }, enabled = !busy) { Text("Refresh") } }
                        home?.let { data ->
                            val rows = listOf("Continue watching" to data.continueWatching, "Next up" to data.nextUp, "Recently added" to data.recentlyAdded)
                            if (rows.all { it.second.isNullOrEmpty() }) item { Text("No videos on Home yet.") }
                            rows.forEach { (title, videos) ->
                                if (!videos.isNullOrEmpty()) {
                                    item { Text(title, color = amber, style = MaterialTheme.typography.titleLarge) }
                                    items(videos) { Text(it.title, style = MaterialTheme.typography.titleMedium) }
                                }
                            }
                        }
                        item { TextButton(enabled = !busy, onClick = {
                            origin = ""; signed = false; home = null; profiles = null; selected = null; error = ""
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
                                phone.signIn(name, password, viewer, pin)
                                signed = true; password = ""; pin = ""
                                home = phone.home()
                            } }, Modifier.fillMaxWidth(), enabled = !busy && (!viewer.hasPin || pin.isNotEmpty())) { Text("Continue") } }
                        }
                        item { TextButton({ profiles = null; selected = null; pin = ""; password = ""; error = "" }, enabled = !busy) { Text("Back") } }
                    }
                    else -> {
                        item { Text("Sign in", style = MaterialTheme.typography.headlineLarge) }
                        item { OutlinedTextField(origin, { origin = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Server address") }, placeholder = { Text("https://media.example.org") }, singleLine = true) }
                        item { OutlinedTextField(name, { name = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Username") }, singleLine = true) }
                        item { OutlinedTextField(password, { password = it }, Modifier.fillMaxWidth(), enabled = !busy, label = { Text("Password") }, singleLine = true, visualTransformation = PasswordVisualTransformation()) }
                        item { Button({ run { profiles = phone.signIn(name, password).also { require(it.isNotEmpty()) } } }, Modifier.fillMaxWidth(), enabled = !busy && origin.isNotBlank() && name.isNotBlank() && password.isNotEmpty()) { Text("Continue") } }
                    }
                }
            }
        }
    }
}

private class TransportError(message: String) : Exception(message)
