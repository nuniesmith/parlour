import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.serialization.json.Json
import parlour.api.Book
import parlour.api.Shelves

private val wire = Json { ignoreUnknownKeys = true }
fun readShelves(body: String) = wire.decodeFromString<Shelves>(body)

// The spike uses the same short local audio sample for each shelf entry.
private val sample = readShelves("""{"continue_listening":[{"id":"1","title":"North Channel",
    "authors":["M. Reid"],"duration_ms":60000}],"recently_added":[]}""")

interface Audio {
    fun playing(): Boolean
    fun position(): Double
    fun play()
    fun pause()
    fun seek(seconds: Double)
}

@Composable
fun Parlour(audio: Audio) {
    val amber = parlourColors.primary
    val books = remember {
        val first = sample.continueListening.single()
        listOf(first) + (2..100).map { first.copy(id = "$it", title = "North Channel · Part $it") }
    }
    var selected by remember { mutableStateOf<Book?>(null) }
    MaterialTheme(colorScheme = darkColorScheme(primary = amber, background = Color(0xff0b0e14))) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
            Column(Modifier.safeContentPadding().padding(20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Text("Parlour", style = MaterialTheme.typography.headlineMedium, color = amber)
                val book = selected
                if (book == null) {
                    Text("Audiobooks", style = MaterialTheme.typography.headlineLarge)
                    LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        items(books, key = { it.id }) { item ->
                            Card(onClick = {
                                audio.pause()
                                audio.seek(0.0)
                                selected = item
                            }, modifier = Modifier.fillMaxWidth()) {
                                Column(Modifier.padding(18.dp)) {
                                    Text(item.title, style = MaterialTheme.typography.titleLarge)
                                    Text(item.authors.joinToString(), color = amber)
                                }
                            }
                        }
                    }
                } else {
                    var playing by remember { mutableStateOf(false) }
                    var elapsed by remember { mutableStateOf(0) }
                    LaunchedEffect(audio) {
                        while (true) {
                            playing = audio.playing()
                            elapsed = audio.position().toInt()
                            delay(250)
                        }
                    }
                    TextButton(onClick = { audio.pause(); selected = null }) { Text("Back to audiobooks") }
                    Text(book.title, style = MaterialTheme.typography.headlineLarge)
                    Text(book.authors.joinToString())
                    Text("$elapsed seconds of ${book.durationMs / 1000}")
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = { audio.seek((elapsed - 10).coerceAtLeast(0).toDouble()) }) { Text("−10 s") }
                        Button(onClick = { if (audio.playing()) audio.pause() else audio.play() }) {
                            Text(if (playing) "Pause" else "Play")
                        }
                        OutlinedButton(onClick = { audio.seek((elapsed + 10).coerceAtMost(60).toDouble()) }) { Text("+10 s") }
                    }
                }
            }
        }
    }
}
