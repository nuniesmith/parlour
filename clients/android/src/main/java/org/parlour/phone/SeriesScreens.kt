package org.parlour.phone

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
import authors
import bookCount
import counts
import initials
import parlour.api.*
import placeIn

@Stable
internal class SeriesPage(series: Series) { var series by mutableStateOf(series) }

/** [library]: only their books in it. */
@Stable
internal class AuthorPage(author: Author, val library: String?) { var author by mutableStateOf(author) }

/** A name that opens its own page. */
@Composable
internal fun NameLink(page: Page, id: String, name: String, open: (String) -> Unit) =
    Text(name, Modifier.remoteFocus(page.left == id).clickable { page.left = id; open(id) }
        .padding(horizontal = if (isTv) 6.dp else 0.dp, vertical = 4.dp), color = MaterialTheme.colorScheme.primary)

@Composable
internal fun Tile(name: String, line: String, modifier: Modifier, open: () -> Unit, cover: @Composable () -> Unit) = ShelfCard(modifier, open) {
    cover()
    Text(name, Modifier.padding(top = 6.dp), style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
    Quiet(line, 2)
}

@Composable
internal fun SeriesTile(api: Connection, series: Series, modifier: Modifier, open: () -> Unit) =
    Tile(series.name, series.counts, modifier, open) { PosterCover(api, series.coverBookId, series.name, Modifier.fillMaxWidth()) }

@Composable
internal fun AuthorTile(author: Author, modifier: Modifier, open: () -> Unit) = Tile(author.name, bookCount(author.bookCount), modifier, open) {
    Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(CircleShape).background(Color(0xff354f49)), Alignment.Center) {
        Text(initials(author.name), Modifier.clearAndSetSemantics {}, style = MaterialTheme.typography.headlineMedium)
    }
}

internal fun LazyListScope.series(api: Connection, page: Page, open: SeriesPage, columns: Int, openBook: (Book) -> Unit, openAuthor: (String) -> Unit) {
    val series = open.series
    item(key = "series") {
        Refresh(open) { open.series = api.phone.series(series.id) }
        Column {
            Text(series.name, style = MaterialTheme.typography.headlineSmall)
            series.authors.forEach { NameLink(page, it.id, it.name, openAuthor) }
            Quiet(series.counts)
        }
    }
    tileGrid(page, series.books.orEmpty(), columns, Book::id, openBook) { book, modifier, click ->
        BookTile(api, book, listOfNotNull(book.placeIn(series.id), book.heardLine).joinToString(" · "), modifier, click)
    }
}

internal fun LazyListScope.author(api: Connection, page: Page, open: AuthorPage, columns: Int, openBook: (Book) -> Unit, openSeries: (String) -> Unit) {
    val author = open.author
    item(key = "author") {
        Refresh(open) { open.author = api.phone.author(author.id, open.library) }
        Column {
            Text(author.name, style = MaterialTheme.typography.headlineSmall)
            Quiet(bookCount(author.bookCount))
        }
    }
    val series = author.series.orEmpty()
    if (series.isNotEmpty()) item(key = "series") { Column {
        Text("Series", style = MaterialTheme.typography.titleLarge)
        series.forEach { NameLink(page, it.id, "${it.name} · ${it.counts}", openSeries) }
    } }
    item { Text("Books", style = MaterialTheme.typography.titleLarge) }
    tileGrid(page, author.books.orEmpty(), columns, Book::id, openBook) { book, modifier, click -> BookTile(api, book, book.heardLine, modifier, click) }
}
