import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import parlour.api.*

/** Someone's page: what they are in (D186). */
class PersonPage(person: Person) { var person by mutableStateOf(person) }

/** Their titles, under what each kind is called. */
internal val Person.shelves get() = listOf("movie" to "Films", "series" to "Shows", "audiobook" to "Books")
    .map { (kind, name) -> name to items.filter { it.kind == kind } }.filter { it.second.isNotEmpty() }

/** "5 films · 1 show" */
internal val Person.counts get() = shelves.joinToString(" · ") { (name, titles) -> "${titles.size} ${name.lowercase().run { if (titles.size == 1) dropLast(1) else this }}" }

/** A face's width in a row on a phone, so that the next one shows. */
internal val FACE = 104.dp

/** Someone's round picture, or their initials. */
@Composable
internal fun Face(name: String, photo: ImageBitmap?) = Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(CircleShape)) {
    // A portrait has its face above the middle.
    if (photo != null) Image(photo, null, Modifier.fillMaxSize(), BiasAlignment(0f, -.6f), ContentScale.Crop) else StandIn(name, initials(name))
}

/** The top of a page that lists titles: someone's, or a film collection's. */
@Composable
internal fun PictureHead(name: String, counts: String, picture: @Composable () -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
    Box(Modifier.width(110.dp)) { picture() }
    Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
        Text(name, style = MaterialTheme.typography.headlineMedium)
        Quiet(counts)
    }
}
