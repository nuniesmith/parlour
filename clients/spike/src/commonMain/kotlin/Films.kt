import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import parlour.api.FilmCollection

/** A film and its sequels (D187). */
class FilmsPage(films: FilmCollection) { var films by mutableStateOf(films) }

/** The server has none of fewer than two. */
internal val FilmCollection.counts get() = "$filmCount films"

/** All of a library or its films' collections, when it has some. */
@Composable
internal fun Views(titles: LibraryTitles, focus: @Composable () -> Modifier = { Modifier }) {
    if (!titles.filters?.collections.isNullOrEmpty()) ChipRow {
        Chip(!titles.collected, { titles.collected = false }, "All", focus())
        Chip(titles.collected, { titles.collected = true }, "Collections", focus())
    }
}
