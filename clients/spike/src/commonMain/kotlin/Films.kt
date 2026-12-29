import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import parlour.api.FilmCollection

/** A film and its sequels (D187). */
class FilmsPage(films: FilmCollection) { var films by mutableStateOf(films) }

/** The server has none of fewer than two. */
internal val FilmCollection.counts get() = "$filmCount films"

/** The choice between a library's views. It has collections only once two of its films belong together. */
@Composable
internal fun Views(titles: LibraryTitles, focus: @Composable () -> Modifier = { Modifier }) = ChipRow {
    TitleView.entries.forEach { view ->
        if (view != TitleView.Collections || !titles.filters?.collections.isNullOrEmpty()) Chip(titles.view == view, { titles.view = view }, view.name, focus())
    }
}
