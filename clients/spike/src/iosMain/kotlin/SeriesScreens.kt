import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import parlour.api.*

internal class SeriesPage(series: Series) { var series by mutableStateOf(series) }

/** [library]: only their books in it. */
internal class AuthorPage(author: Author, val library: String?) { var author by mutableStateOf(author) }

/** A name that opens its own page. */
@Composable
internal fun NameLink(name: String, enabled: Boolean, open: () -> Unit) =
    Text(name, Modifier.clickable(enabled = enabled, onClick = open).padding(vertical = 4.dp), color = MaterialTheme.colorScheme.primary)

@Composable
private fun Tile(name: String, line: String, enabled: Boolean, modifier: Modifier, open: () -> Unit, cover: @Composable () -> Unit) =
    Column(modifier.clickable(enabled = enabled, onClick = open)) {
        cover()
        Spacer(Modifier.height(8.dp))
        Text(name, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Quiet(line)
    }

@Composable
internal fun SeriesTile(api: Phone, series: Series, enabled: Boolean, modifier: Modifier, open: (String) -> Unit) =
    Tile(series.name, series.counts, enabled, modifier, { open(series.id) }) { PosterCover(api, series.coverBookId, series.name, Modifier.fillMaxWidth()) }

@Composable
internal fun AuthorTile(author: Author, enabled: Boolean, modifier: Modifier, open: (String) -> Unit) =
    Tile(author.name, bookCount(author.bookCount), enabled, modifier, { open(author.id) }) {
        Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(CircleShape).background(Color(0xff354f49)), contentAlignment = Alignment.Center) {
            Text(initials(author.name), Modifier.clearAndSetSemantics {}, style = MaterialTheme.typography.headlineMedium)
        }
    }

internal fun LazyListScope.series(api: Phone, page: SeriesPage, columns: Int, enabled: Boolean, open: (Book) -> Unit, openAuthor: (String) -> Unit) {
    val series = page.series
    item(key = "series") {
        Refresh(page) { page.series = api.series(series.id) }
        Column {
            Text(series.name, style = MaterialTheme.typography.headlineMedium)
            series.authors.forEach { NameLink(it.name, enabled) { openAuthor(it.id) } }
            Quiet(series.counts)
        }
    }
    bookGrid(api, series.books.orEmpty(), columns, enabled, open) { listOfNotNull(it.placeIn(series.id), it.heardLine).joinToString(" · ") }
}

internal fun LazyListScope.author(api: Phone, page: AuthorPage, columns: Int, enabled: Boolean, open: (Book) -> Unit, openSeries: (String) -> Unit) {
    val author = page.author
    item(key = "author") {
        Refresh(page) { page.author = api.author(author.id, page.library) }
        Column {
            Text(author.name, style = MaterialTheme.typography.headlineMedium)
            Quiet(bookCount(author.bookCount))
        }
    }
    val series = author.series.orEmpty()
    if (series.isNotEmpty()) item(key = "series") { Column {
        Text("Series", style = MaterialTheme.typography.titleLarge)
        series.forEach { NameLink("${it.name} · ${it.counts}", enabled) { openSeries(it.id) } }
    } }
    item { Text("Books", style = MaterialTheme.typography.titleLarge) }
    bookGrid(api, author.books.orEmpty(), columns, enabled, open) { it.heardLine }
}
