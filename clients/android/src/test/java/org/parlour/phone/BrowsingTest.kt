package org.parlour.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.drawToBitmap
import RAIL_LABELS
import kotlinx.serialization.json.*
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.*
import org.junit.Assume.assumeFalse
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w390dp-h820dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class BrowsingTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    private val calls = CopyOnWriteArrayList<String>()
    /** Paths the server fails for now. */
    private val broken = CopyOnWriteArrayList<String>()

    private val picture = ByteArrayOutputStream().also { out ->
        Bitmap.createBitmap(300, 450, Bitmap.Config.ARGB_8888).also { Canvas(it).drawColor(0xff2e5a7a.toInt()) }.compress(Bitmap.CompressFormat.PNG, 100, out)
    }.toByteArray()

    private fun film(n: Int) = """{"id":"f$n","kind":"movie","title":"Film $n","year":${1900 + n},"has_poster":${n % 3 != 0}}"""
    private val episode = """{"id":"e2","kind":"episode","title":"Low Tide","series_title":"Harbour","season_number":1,"episode_number":2,"poster_item_id":"h"}"""

    // What the profile likes and prefers, as the server keeps it.
    private var profile = buildJsonObject {
        put("id", "p"); put("name", "Alex"); put("has_pin", false); put("segment_skip", "button"); put("autoplay_next", true); put("subtitle_mode", "auto")
        putJsonArray("home_rails") { RAIL_LABELS.keys.forEach { addJsonObject { put("id", it); put("visible", true) } } }
    }
    private var state = """{"played":false,"is_favorite":false}"""
    private var wholeShow = false
    private var genres = emptyList<String>()
    private var rowKind = "because"

    /** A row for the newest films. */
    private var latest = ""

    // Asking for titles.
    private var admin = false
    private var arrived = "[]"
    private var refusal: String? = null
    private var asked = """{"id":"r0","title":"Old Pier","season":0,"status":"no-releases","reason":"No indexer found it."}"""
    private fun candidate(id: Int, title: String) = """{"provider_id":$id,"title":"$title","year":2020,"overview":"$title in winter.","poster_url":"https://img.test/t/p/original/$id.jpg"}"""

    private fun asking(method: String, path: String): String? = when {
        path == "discover/movie" -> """[{"title":"Trending","items":[${candidate(7, "Bay")},${candidate(8, "Cove")}]}]"""
        path == "discover/series" -> """[{"title":"Popular","items":[${candidate(7, "Dunes")}]}]"""
        path == "requests/search" -> """{"results":[${candidate(7, "Bay")},${candidate(9, "Estuary")}],"owned":[9]}"""
        path == "requests/seasons/7" -> "[1,2,3]"
        path == "requests/notifications" -> if (method == "DELETE") { arrived = "[]"; "" } else arrived
        path == "requests/books" -> { asked += ""","""+"""{"id":"r1","title":"Emma","season":0,"status":"pending","book_kind":"ebooks"}"""; "{}" }
        path == "requests" -> if (method == "GET") "[$asked]" else "{}"
        else -> null
    }

    private fun personal(method: String, path: String, seed: String?, sent: JsonElement?): String? {
        val row = """{"kind":"$rowKind","seed":"Film 1","items":[${film(if (seed == null) 11 else 12).dropLast(1)},"impression":"i1"}]}"""
        return when {
            path == "auth/me" -> """{"active_profile":$profile}"""
            path == "profiles/p" && method == "PATCH" -> { profile = JsonObject(profile + sent!!.jsonObject.filterKeys { !it.startsWith("clear_") }); "$profile" }
            path == "items/h/mark" -> { wholeShow = sent!!.jsonObject["played"]!!.jsonPrimitive.boolean; """{"played":$wholeShow,"is_favorite":false}""" }
            path.endsWith("/mark") -> { state = JsonObject(Json.parseToJsonElement(state).jsonObject + sent!!.jsonObject.mapKeys { if (it.key == "favorite") "is_favorite" else it.key }).toString(); state }
            path == "recommendations/genres" -> { if (sent != null) genres = sent.jsonArray.map { it.jsonPrimitive.content }
                listOf("Action", "Comedy", "Crime", "Drama", "Horror", "War").joinToString(",", "[", "]") { """{"genre":"$it","selected":${it in genres}}""" } }
            path == "recommendations" -> "[$row]"
            path.endsWith("feedback") -> "{}"
            else -> null
        }
    }

    private fun answer(url: HttpUrl): String {
        val path = url.encodedPath.substringAfter("/api/v1/")
        return when {
            path == "server/identity" -> """{"server_id":"test"}"""
            path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":false}]"""
            path == "home" -> """{"libraries":[{"name":"Movies","id":"m","kind":"movies"},{"name":"Books","id":"b","kind":"audiobooks"}],
                "continue_watching":[{"id":"e3","kind":"episode","title":"Storm","series_title":"Harbour","season_number":1,"episode_number":3,"position_ms":600000,"duration_ms":2400000,"wide_artwork":"items/e3/artwork/still"}],"next_up":[$episode],"recently_added":[${film(1)},${film(2)}]$latest}"""
            path == "libraries/m/filters" -> """{"kinds":["movie","series"],"genres":["Drama","Sci-Fi & Fantasy"],"ratings":["PG"],"years":[2024,1999],
                "collections":[{"id":70,"name":"Quay Collection","picture":"film-collections/70/artwork","film_count":2}]}"""
            path == "film-collections/70" -> """{"id":70,"name":"Quay Collection","picture":"film-collections/70/artwork","film_count":2,"items":[${film(4)},${film(5)}]}"""
            path == "libraries/m/items" -> {
                val from = url.queryParameter("after")?.drop(1)?.toInt()?.plus(1) ?: 1
                (from..minOf(from + 59, 130)).joinToString(",", "[", "]") { film(it) }
            }
            path == "podcasts/transcript-search" -> "[]"
            path == "search" -> if (url.queryParameter("q") == "harbour & sons") """{"items":[]}"""
                else if (url.queryParameter("q") == "harbour") """{"items":[{"id":"h","kind":"series","title":"Harbour"}]}"""
                else """{"items":[${film(7)}],"episodes":[$episode],"people":[{"id":"n","name":"Nora Quill","items":[${film(8)}]}]}"""
            // At its end from the start, so what follows it shows at once.
            path == "items/e2/playback-info" -> """{"item_id":"e2","file_id":"x","stream_url":"/api/v1/stream/x","stream_kind":"hls","resume_position_ms":0,"duration_ms":0,"subtitles":[],"autoplay_next":false}"""
            path == "items/s1" -> """{"id":"s1","library_id":"m","kind":"season","title":"Season 1","unwatched_episodes":2,"children":[${episode.dropLast(1)},"user_state":$state},
                {"id":"e3","duration_ms":2520000,"wide_artwork":"items/e3/artwork/still","kind":"episode","title":"Storm","season_number":1,"episode_number":3,"episode_number_end":4}]}"""
            path == "items/h/next-episodes" -> if ("\"played\":true" in state) """[{"id":"e3","kind":"episode","title":"Storm","season_number":1,"episode_number":3,"episode_number_end":4}]""" else "[$episode]"
            path == "items/h" -> """{"id":"h","kind":"series","title":"Harbour","has_poster":true,"user_state":{"played":$wholeShow,"is_favorite":false},"unwatched_episodes":${if (wholeShow) 0 else 2},
                "images":[{"kind":"backdrop","path":"/h.jpg"}],"children":[{"id":"s1","kind":"season","title":"Season 1","unwatched_episodes":${if (wholeShow) 0 else if ("\"played\":true" in state) 1 else 2}}]}"""
            path == "items/e2" -> """{"id":"e2","kind":"episode","title":"Low Tide","series_id":"h","series_title":"Harbour","season_number":1,"episode_number":2}"""
            path == "items/f2" -> film(2).dropLast(1) + ""","editions":[{"file_id":"std","name":null,"duration_ms":6120000,"selected":true},{"file_id":"cut","name":"Final Cut","duration_ms":7500000,"selected":false}],
                "extras":[{"id":"x1","kind":"extra","title":"Trailer","what":"Trailer","duration_ms":120000,"wide_artwork":"items/x1/artwork/still","user_state":{"position_ms":0,"played":true,"is_favorite":false}},
                    {"id":"x2","kind":"extra","title":"The Pier","what":"Deleted scene","duration_ms":240000,"wide_artwork":"items/x2/artwork/still","user_state":{"position_ms":60000,"played":false,"is_favorite":false}}]}"""
            path == "people/n" -> """{"id":"n","name":"Nora Quill","photo":"people/n/artwork","items":[{"id":"h","kind":"series","title":"Harbour"},${film(8)}]}"""
            path.startsWith("items/") -> film(path.substringAfter("items/f").toInt()).dropLast(1) + ""","library_id":"m","overview":"A lighthouse keeper’s daughter finds letters that were never sent.",
                "user_state":$state,"genres":["Drama","Mystery"],"content_rating":"PG-13","vote_average":7.96,"files":[{"id":"x","duration_ms":6120000}],
                "images":[{"kind":"backdrop","path":"/a.jpg"}],"cast":[{"id":"n","name":"Nora Quill","photo":"people/n/artwork","character_name":"Amélie"},{"name":"Tom Reed"}],"similar":[${film(9)}],
                "collection":${if (path == "items/f4") """{"id":70,"name":"Quay Collection","film_count":2,"items":[${film(5)}]}""" else "null"}}"""
            else -> "{}"
        }
    }

    /** What is in the one playlist (D189). */
    private val listed = CopyOnWriteArrayList(listOf("f4", "e2", "f5"))
    private fun playlists(method: String, path: String, sent: JsonElement?): String? {
        if (!path.startsWith("playlists")) return null
        sent?.jsonObject?.get("item_id")?.let { listed += it.jsonPrimitive.content }
        val entries = listed.joinToString(",") { id ->
            val title = if (id == "e2") episode else if (id == "s1") """{"id":"e3","kind":"episode","title":"Storm","series_title":"Harbour","season_number":1,"episode_number":3}""" else film(id.drop(1).toInt())
            """{"id":"x$id","video":${title.dropLast(1)},"library_id":"m","duration_ms":6000000,"wide_artwork":"items/$id/artwork/backdrop",
                "user_state":{"played":${id == "f4"},"is_favorite":false,"position_ms":${if (id == "e2") 1500000 else 0}}}}"""
        }
        val covers = listed.take(4).joinToString(",") { "\"/api/v1/items/$it/artwork/poster?v=w300\"" }
        val list = """{"id":"pl","library_id":null,"library_kind":"videos","name":"Friday night","item_count":${listed.size},"duration_ms":18000000,"contains":false,"covers":[$covers],"items":[$entries]}"""
        return if (method == "GET" && path == "playlists") "[$list]" else list
    }

    private val searches = java.util.concurrent.CopyOnWriteArrayList(listOf("tide", "harbour & sons"))
    private fun recent(method: String, path: String, sent: JsonElement?): String? {
        if (!path.startsWith("search/recent")) return null
        if (method == "POST") sent!!.jsonObject["query"]!!.jsonPrimitive.content.let { searches -= it; searches.add(0, it) }
        if (method == "DELETE") if (path == "search/recent") searches.clear() else searches.removeIf { path.endsWith("/id-${it.length}") }
        return buildJsonArray { searches.forEach { addJsonObject { put("id", "id-${it.length}"); put("query", it) } } }.toString()
    }

    private fun start() {
        // Dialogs too: each has a window of its own.
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(!isTv)
        val client = OkHttpClient.Builder().addInterceptor(noPhone).addInterceptor { chain ->
            val url = chain.request().url
            val path = url.encodedPath.substringAfter("/api/v1/")
            val method = chain.request().method
            val sent = chain.request().body?.let { okio.Buffer().also(it::writeTo).readUtf8() }?.takeIf { it.isNotEmpty() }
            if (url.host == "img.test") {
                calls += "$url signed=${chain.request().header("Authorization") != null}"
                return@addInterceptor Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(200).message("").body(picture.toResponseBody()).build()
            }
            val refused = refusal?.takeIf { method == "POST" && path == "requests" }
            if (path.endsWith("playback-info")) calls += "plays ${url.encodedQuery}"
            if ("artwork" !in path) calls += if (method == "GET") path + url.encodedQuery?.let { "?$it" }.orEmpty() else listOfNotNull(method, path, sent).joinToString(" ")
            val taken = method == "PATCH" && sent == """{"name":"Sam"}"""
            val body = if ("artwork" in path) picture.toResponseBody()
                else if (taken) "{}".toResponseBody()
                else if (refused != null) """{"error":{"code":"forbidden","message":"$refused"}}""".toResponseBody()
                else (recent(method, path, sent?.let(Json::parseToJsonElement)) ?: playlists(method, path, sent?.let(Json::parseToJsonElement)) ?: asking(method, path) ?: personal(method, path, url.queryParameter("seed"), sent?.let(Json::parseToJsonElement)) ?: answer(url)).toResponseBody()
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(if (path in broken) 500 else if (taken) 409 else if (refused != null) 403 else 200).message("").body(body).build()
        }.build()
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("browsing", 0)
        store.edit().putString("https://home.example.com", """{"identity":{"server_id":"test"},"addresses":{},"token":"t","admin":$admin}""").commit()
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            LaunchedEffect(Unit) { if (isTv) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard) }
            ParlourPhone(Accounts(store, client), Listening(RuntimeEnvironment.getApplication()))
        }
        click("home.example.com")
        click("Alex")
        shown("Movies")
    }

    private fun until(what: String, check: () -> Boolean) = try { ui.waitUntil(10_000) { ui.waitForIdle(); check() } } // Idle, so that lists lay out.
        catch (e: ComposeTimeoutException) { throw AssertionError("$what: $calls", e) }
    private fun shown(text: String) = until("no “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
    private fun click(text: String) { shown(text); ui.onNodeWithText(text).performClick() }
    private fun on(text: String) = ui.onAllNodes(isFocused() and (hasText(text) or hasAnyDescendant(hasText(text)))).fetchSemanticsNodes().isNotEmpty()
    private fun focused(text: String) = until("“$text” has no focus") { on(text) }
    private fun press(vararg codes: Int) = codes.forEach { code ->
        ui.runOnIdle { for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) ui.activity.dispatchKeyEvent(KeyEvent(action, code)) }
        ui.waitForIdle()
    }
    private fun back() = ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
    private fun picture(name: String) {
        repeat(5) { ui.waitForIdle(); Thread.sleep(50); ui.mainClock.advanceTimeByFrame() } // Artwork comes from another thread.
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
    private fun dialogPicture(name: String) {
        val image = ui.runOnIdle { org.robolectric.shadows.ShadowDialog.getLatestDialog().window!!.decorView.drawToBitmap() }
        File("build/$name-${BuildConfig.FLAVOR}.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
    private fun pages() = calls.filter { it.startsWith("libraries/m/items") }

    @Test fun aLibraryLoadsAsItScrollsAndKeepsItsFilters() {
        assumeFalse(isTv)
        start()
        click("Movies")
        shown("Film 1")
        ui.mainClock.advanceTimeBy(2_000)
        assertEquals("one page until it is scrolled", listOf("libraries/m/items?sort=title&limit=60"), pages())
        picture("find-library")
        broken += "libraries/m/items"
        val list = ui.onAllNodes(hasScrollToNodeAction()).onFirst()
        list.performScrollToIndex(20)
        shown("Could not load more titles.")
        broken.clear()
        click("Retry")
        until("no second page") { "libraries/m/items?sort=title&limit=60&after=f60" in pages() }
        list.performScrollToIndex(22)
        shown("Film 61")

        list.performScrollToIndex(0)
        click("Genre")
        click("Sci-Fi & Fantasy")
        until("not filtered") { "libraries/m/items?sort=title&genre=Sci-Fi%20%26%20Fantasy&limit=60" in pages() }
        click("Newest")
        until("the filter went away") { "libraries/m/items?sort=year&genre=Sci-Fi%20%26%20Fantasy&limit=60" in pages() }
        click("Favourites")
        until("not only favourites") { "libraries/m/items?sort=year&favorite=true&genre=Sci-Fi%20%26%20Fantasy&limit=60" in pages() }
        click("Clear")
        until("not cleared") { "libraries/m/items?sort=year&limit=60" in pages() }

        // The letters go with the title order.
        ui.onNodeWithContentDescription("Go to H").assertDoesNotExist()
        click("Title")
        until("no letters") { ui.onAllNodesWithContentDescription("Go to H").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithContentDescription("Go to H").performClick()
        until("not at the letter") { "libraries/m/items?sort=title&from=H&limit=60" in pages() }
    }

    @Test fun searchFindsTitlesEpisodesAndPeople() {
        assumeFalse(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("harbour & sons")
        shown("No matches for “harbour & sons”.")
        assertTrue("$calls", "search?q=harbour%20%26%20sons" in calls)
        ui.onNode(hasSetTextAction()).performTextReplacement("tide")
        for (text in listOf("Film 7", "S1:E2 · Low Tide", "Nora Quill", "Film 8")) shown(text)
        picture("find-search")
        // An episode's page names its show, which leads there.
        ui.onNodeWithText("S1:E2 · Low Tide").performClick()
        shown("S1:E2")
        ui.onNodeWithText("Harbour").performClick()
        shown("Season 1")
        back()
        shown("S1:E2")
        back()
        shown("tide")
        click("Film 7")
        shown("1907 · PG-13 · ★ 8.0 · 1 h 42 min")
        picture("find-detail")
        for (text in listOf("Drama, Mystery", "Amélie")) ui.onNodeWithText(text).assertExists()
        // D186: someone in the cast leads to what else they are in, and so does their name in the results.
        ui.onNodeWithText("Tom Reed").assertHasNoClickAction()
        ui.onNodeWithText("Nora Quill").performScrollTo().performClick()
        shown("1 film · 1 show")
        assertTrue(top("Films") < top("Film 8") && top("Film 8") < top("Shows") && top("Shows") < top("Harbour"))
        picture("find-person")
        click("Film 8")
        shown("1908 · PG-13 · ★ 8.0 · 1 h 42 min")
        back(); back()
        shown("Amélie")
        back()
        click("Nora Quill")
        shown("1 film · 1 show")
        called("""POST search/recent {"query":"tide"}""")
        back()
        click("Film 7")
        ui.onAllNodes(hasScrollToIndexAction()).onFirst().performScrollToIndex(4)
        ui.waitForIdle()
        shown("More like this")
        picture("find-detail-end")
    }

    /** D187 */
    @Test fun aFilmLeadsToItsCollection() {
        assumeFalse(isTv)
        start()
        click("Movies")
        shown("Film 1")
        click("Collections")
        gone("Film 1")
        gone("Newest")
        ui.onNodeWithContentDescription("Go to H").assertDoesNotExist()
        ui.mainClock.advanceTimeBy(2_000)
        assertEquals("titles nobody sees", 1, pages().size)
        picture("find-collections")
        click("Quay Collection")
        shown("Film 5")
        ui.onNodeWithText("2 films").assertExists()
        picture("find-collection")
        click("Film 4")
        shown("1904 · PG-13 · ★ 8.0 · 1 h 42 min")
        ui.onAllNodes(hasScrollToIndexAction()).onFirst().performScrollToIndex(5)
        picture("find-collection-row")
        shown("Film 5")
        click("Quay Collection")
        shown("Film 4")
        back(); back(); back()
        click("All")
        shown("Film 1")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteGoesThroughACollection() {
        assumeTrue(isTv)
        start()
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        shown("Collections")
        focused("Title")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("All")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER)
        gone("Film 1")
        focused("Collections")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Quay Collection")
        picture("find-collections")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Film 4")
        picture("find-collection")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        var presses = 0
        while (ui.onAllNodes(isFocused() and hasText("Quay Collection")).fetchSemanticsNodes().isEmpty()) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300); assertTrue("never got to the row", ++presses < 9) }
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Film 5")
        picture("find-collection-row")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        back()
        focused("Film 5")
        press(KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Film 4")
        back()
        focused("Quay Collection")
        back(); back()
        focused("Quay Collection")
    }

    /** D189 */
    @Test fun aPlaylistOfFilmsAndEpisodesPlaysOn() {
        assumeFalse(isTv)
        start()
        click("Movies")
        shown("Film 1")
        click("Playlists")
        gone("Film 1")
        gone("Newest")
        ui.onNodeWithContentDescription("Go to H").assertDoesNotExist()
        shown("3 titles · 5 h")
        ui.mainClock.advanceTimeBy(2_000)
        assertEquals("titles nobody sees", 1, pages().size)
        picture("list-library")
        click("Friday night")
        for (line in listOf("1904 · 1 h 40 min · Watched", "Harbour · S1:E2 · 1 h 15 min left", "1905 · 1 h 40 min")) shown(line)
        picture("list-page")
        // From the first one that wasn't watched to its end, though the server names nothing after it.
        click("Play")
        shown("Next film")
        ui.onNodeWithText("Film 5").assertExists()
        until("not e2") { calls.any { it.startsWith("POST items/e2/playback-info") } }
        val reads = calls.count { it.startsWith("playlists/pl?") }
        back()
        until("the page isn't read again") { calls.count { it.startsWith("playlists/pl?") } > reads }
        ui.onNode(hasContentDescription("More for Film 4")).performClick()
        click("Play from here")
        until("not f4") { calls.any { it.startsWith("POST items/f4/playback-info") } }
        back()
        shown("Rename")
    }

    // A narrow screen: on a wider one Robolectric never settles while any dialog shows a text field.
    @Test @Config(qualifiers = "w320dp-h820dp-xhdpi")
    fun aFilmOrAWholeSeasonGoesInAPlaylist() {
        assumeFalse(isTv)
        start()
        click("Movies")
        click("Film 1")
        click("Playlist")
        shown("Friday night")
        assertEquals("playlists?library_id=m&item_id=f1", calls.last { it.startsWith("playlists?") })
        ui.onNodeWithText("Friday night").performClick()
        shown("✓ Friday night")
        assertEquals("""POST playlists/pl/items {"item_id":"f1"}""", calls.last { it.startsWith("POST playlists") })
        click("Done")
        gone("Done")
        back(); back()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("harbour")
        click("Harbour")
        click("Season 1")
        shown("2. Low Tide")
        click("Playlist")
        shown("Friday night")
        broken += "playlists/pl/items"
        ui.onNodeWithText("Friday night").performClick()
        shown("Could not add it. Its episodes may all be in there already.")
        broken.clear()
        ui.onNodeWithText("Friday night").performClick()
        shown("✓ Friday night")
        dialogPicture("list-add")
        assertEquals("""POST playlists/pl/items {"item_id":"s1"}""", calls.last { it.startsWith("POST playlists") })
        click("Done")
        gone("Done")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteGoesThroughAPlaylist() {
        assumeTrue(isTv)
        start()
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Title")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("All")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Playlists")
        shown("Friday night")
        picture("list-library")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Friday night")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        picture("list-page")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        shown("Next film")
        back()
        focused("Play")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Film 4")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Thumbs up")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Playlist")
        back()
        focused("Film 4")
        back()
        focused("Friday night")
    }

    @Test @Config(qualifiers = "w320dp-h900dp-mdpi")
    fun theRemotePutsAFilmInAPlaylist() {
        assumeTrue(isTv)
        start()
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Title")
        shown("Film 1")
        press(KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Film 1")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Not interested")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Friday night")
        ui.onNode(isFocused() and hasText("Friday night")).performKeyInput { pressKey(androidx.compose.ui.input.key.Key.DirectionCenter) }
        focused("✓ Friday night")
        assertEquals("""POST playlists/pl/items {"item_id":"f1"}""", calls.last { it.startsWith("POST playlists") })
        dialogPicture("list-add")
        click("Done")
        gone("Done")
        focused("Playlist")
    }

    /** D158: the choice is beside Play, on a phone and with the remote. */
    @Test @Config(qualifiers = "w600dp-h1400dp-xhdpi")
    fun aFilmOffersItsEditions() {
        start()
        shown("Film 2")
        if (isTv) {
            ui.onNodeWithText("Film 2").requestFocus()
            press(KeyEvent.KEYCODE_DPAD_CENTER)
            focused("Play")
            press(KeyEvent.KEYCODE_DPAD_RIGHT)
            focused("Standard · 1 h 42 min")
            press(KeyEvent.KEYCODE_DPAD_CENTER)
        } else {
            click("Film 2")
            click("Standard · 1 h 42 min")
        }
        click("Final Cut · 2 h 5 min")
        gone("Standard · 1 h 42 min")
        picture("find-editions")
        click("Play")
        called("plays client=android&file_id=cut")
    }

    /** D188: an extra plays at once, and never the film's edition. */
    @Test @Config(qualifiers = "w600dp-h1400dp-xhdpi")
    fun aFilmsExtrasPlay() {
        start()
        shown("Film 2")
        if (isTv) {
            ui.onNodeWithText("Film 2").requestFocus()
            press(KeyEvent.KEYCODE_DPAD_CENTER)
            focused("Play")
        } else click("Film 2")
        shown("Extras")
        for (line in listOf("2 min", "Deleted scene · 4 min", "25% watched")) ui.onNodeWithText(line).assertExists()
        ui.onAllNodesWithText("Watched").assertCountEquals(2) // The film's button, and the trailer's tick.
        picture("find-extras")
        if (isTv) {
            var presses = 0
            // Down goes to whichever is nearest.
            while (!on("2 min") && !on("The Pier")) { press(KeyEvent.KEYCODE_DPAD_DOWN); assertTrue("never got to the row", ++presses < 9) }
            if (on("2 min")) press(KeyEvent.KEYCODE_DPAD_RIGHT)
            focused("The Pier")
            picture("find-extras")
            press(KeyEvent.KEYCODE_DPAD_CENTER)
        } else click("The Pier")
        until("the extra doesn't play") { calls.any { it.startsWith("POST items/x2/playback-info") } }
        called("plays client=android")
        val reads = calls.count { it == "items/f2" }
        back()
        shown("Extras")
        until("the page isn't read again") { calls.count { it == "items/f2" } > reads }
        if (isTv) focused("The Pier")
    }

    /** D134: a file that holds several episodes names them all. */
    @Test fun aSeasonListsTheEpisodesInOneFile() {
        assumeFalse(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("harbour")
        click("Harbour")
        shown("2 episodes left")
        shown("Play S1:E2")
        picture("find-show")
        click("Season 1")
        shown("3–4. Storm")
        shown("42 min")
        // Marked on its own page, it is ticked in the pages behind.
        click("2. Low Tide")
        click("Watched")
        marked("Watched")
        back()
        until("not ticked") { ui.onAllNodesWithText("Watched").fetchSemanticsNodes().size == 2 } // Its row, beside the season's own.
        picture("find-season")
        back()
        shown("1 episode left")
        // Play goes on with what is left.
        click("Play S1:E3–4")
        until("the episode didn't open") { calls.any { it.startsWith("plays ") } }
    }

    /** D165: a show's page marks every episode, once that is confirmed. */
    @Test fun aWholeShowIsMarked() {
        assumeFalse(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("harbour")
        click("Harbour")
        click("Watched")
        shown("Mark all of “Harbour” as watched?")
        click("Cancel")
        gone("Cancel")
        assertTrue("$calls", calls.none { "/mark" in it })
        click("Watched")
        click("Mark watched")
        called("""POST items/h/mark {"played":true}""")
        marked("Watched")
        until("its seasons are as they were") { calls.count { it == "items/h" } == 2 }
        gone("2 episodes left")
    }

    private fun marked(text: String, on: Boolean = true) =
        until("“$text” isn't ${if (on) "on" else "off"}") { ui.onAllNodes(hasText(text) and if (on) isSelected() else isNotSelected()).fetchSemanticsNodes().size == 1 }
    private fun called(call: String) = until("no “$call”") { call in calls }
    private fun rails() = profile["home_rails"]!!.jsonArray.map { it.jsonObject["id"]!!.jsonPrimitive.content }
    private fun gone(text: String) = until("still “$text”") { ui.onAllNodesWithText(text).fetchSemanticsNodes().isEmpty() }
    /** How far down the screen a row is. */
    private fun top(text: String) = ui.onNodeWithText(text).fetchSemanticsNode().positionInRoot.y

    @Test @Config(qualifiers = "w390dp-h2400dp-xhdpi")
    fun aRecommendationIsOpenedMarkedAndRated() {
        assumeFalse(isTv)
        start()
        shown("Because you watched Film 1")
        assertTrue(top("Next up") < top("Because you watched Film 1") && top("Because you watched Film 1") < top("Recently added"))
        picture("personal-home")
        click("Film 11")
        called("POST recommendations/i1/open {}")
        shown("Film 12") // More like this comes from the recommendations.
        assertTrue("$calls", "recommendations?seed=f11" in calls)
        ui.onNodeWithText("Film 9").assertDoesNotExist()
        click("Watched")
        called("""POST items/f11/mark {"played":true}""")
        marked("Watched")
        click("Favourite")
        called("""POST items/f11/mark {"favorite":true}""")
        marked("Favourite")
        click("Thumbs up")
        called("""PUT items/f11/feedback {"signal":"up"}""")
        marked("Thumbs up")
        picture("personal-detail")
        click("Thumbs up")
        called("DELETE items/f11/feedback")
        marked("Thumbs up", on = false)
        val before = calls.count { it == "home" }
        back()
        until("Home kept its old rows") { calls.count { it == "home" } == before + 1 }
        // Nothing changed this time.
        click("Film 11")
        marked("Watched")
        back()
        shown("Next up")
        assertEquals(before + 1, calls.count { it == "home" })
    }

    @Test @Config(qualifiers = "w390dp-h2400dp-xhdpi")
    fun upToFiveGenresStartARecommendation() {
        assumeFalse(isTv)
        rowKind = "popular"
        start()
        shown("Top rated in your library")
        val all = listOf("Action", "Comedy", "Crime", "Drama", "Horror")
        all.forEachIndexed { i, genre -> click(genre); called("PUT recommendations/genres " + all.take(i + 1).joinToString(",", "[", "]") { "\"$it\"" }) }
        until("no limit") { ui.onAllNodes(hasText("War") and isNotEnabled()).fetchSemanticsNodes().size == 1 }
        ui.onNodeWithText("Horror").assertIsSelected()
        picture("personal-genres")
        click("Crime")
        called("""PUT recommendations/genres ["Action","Comedy","Drama","Horror"]""")
        until("still full") { ui.onAllNodes(hasText("War") and isEnabled()).fetchSemanticsNodes().size == 1 }
    }

    @Test @Config(qualifiers = "w390dp-h2400dp-xhdpi")
    fun preferencesAreSavedAndHomeFollows() {
        assumeFalse(isTv)
        start()
        click("Settings")
        ui.onNodeWithText("Users").assertDoesNotExist()
        click("Playback")
        shown("For Alex, on every device.")
        click("Skip automatically")
        called("""PATCH profiles/p {"segment_skip":"auto"}""")
        click("Play the next episode after a countdown")
        called("""PATCH profiles/p {"autoplay_next":false}""")
        back(); click("Subtitles")
        click("Never")
        called("""PATCH profiles/p {"subtitle_mode":"never"}""")
        back(); click("Playback")
        ui.onNode(hasSetTextAction() and hasText("Audio language")).performTextInput("de")
        ui.onNodeWithContentDescription("Save audio language").performClick()
        called("""PATCH profiles/p {"audio_lang":"de"}""")
        back(); click("Profile")
        ui.onNodeWithContentDescription("Green").performClick()
        called("""PATCH profiles/p {"avatar_color":"#3d9970"}""")
        ui.onNode(hasSetTextAction() and hasText("Profile name")).performTextReplacement("Sam")
        ui.onNodeWithContentDescription("Save profile name").performClick()
        shown("You already have a profile with that name.")
        shown("For Alex, on every device.")
        back(); picture("shell-settings-listener"); click("Home Screen")
        ui.onNodeWithText("Continue listening (always shown)").assertIsNotEnabled()
        ui.onNodeWithText("Next up").performClick()
        until("not hidden") { profile["home_rails"]!!.jsonArray[2].jsonObject["visible"]!!.jsonPrimitive.boolean.not() }
        ui.onNodeWithContentDescription("Move Recently added up").performClick()
        until("not moved") { rails().indexOf("recently_added") < rails().indexOf("recommendations") }
        ui.onNodeWithText("Libraries").performClick()
        until("still visible") { profile["home_rails"]!!.jsonArray.map { it.jsonObject }.first { it["id"]!!.jsonPrimitive.content == "libraries" }["visible"]!!.jsonPrimitive.boolean.not() }
        click("Home")
        gone("Next up")
        assertTrue(top("Recently added") < top("Because you watched Film 1"))
        gone("Movies")
        shown("Discover")
        // The libraries are still one tab away.
        click("Search")
        click("Movies")
        shown("Newest")
        click("Settings"); click("Home Screen")
        click("Reset Home to default")
        until("not reset") { rails() == RAIL_LABELS.keys.toList() }
        click("Home")
        shown("Next up")
    }

    @Test @Config(qualifiers = "w390dp-h844dp-xhdpi")
    fun theTabsLeadEverywhereAndAnAdminManagesTheServer() {
        assumeFalse(isTv)
        admin = true
        latest = ""","latest":[{"library_id":"m","library_name":"Movies","items":[${film(21)}]}]"""
        start()
        ui.onNodeWithText("25% watched").assertExists()
        assertTrue("no Live TV library, no tab", ui.onAllNodesWithText("Live TV").fetchSemanticsNodes().isEmpty())
        picture("shell-home")
        click("Movies"); shown("Newest")
        click("Downloads")
        shown("Nothing downloaded. Open a title and choose Download.")
        ui.onNodeWithText("Back").assertDoesNotExist()
        click("Settings")
        picture("shell-settings")
        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(4)
        picture("shell-settings-server")
        ui.onNodeWithText("Users").performClick()
        shown("Server admin")
        fun find(view: android.view.View): android.webkit.WebView? = view as? android.webkit.WebView
            ?: (view as? android.view.ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { find(group.getChildAt(it)) } }
        assertEquals("https://home.example.com/admin/users", ui.runOnIdle { find(ui.activity.window.decorView)?.url })
        click("Done")
        // A tab's own page goes back to Home.
        back()
        shown("Discover")
        // So does the picture in Home's corner to Settings, and a row's heading to its library.
        ui.onNodeWithContentDescription("Settings for Alex").performClick()
        shown("Home Screen")
        back()
        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(6)
        click("Latest in Movies")
        shown("Newest")
    }

    @Test @Config(qualifiers = "w390dp-h2400dp-xhdpi")
    fun titlesAreAskedForAndARefusalSaysWhy() {
        assumeFalse(isTv)
        admin = true
        arrived = """[{"id":"n1","title":"Harbour","season":2}]"""
        start()
        shown("Available: Harbour · Season 2")
        picture("asking-home")
        click("Dismiss")
        called("""DELETE requests/notifications ["n1"]""")
        gone("Available: Harbour · Season 2")

        click("Discover")
        shown("Cove")
        // From TMDB's own server, at a phone's size, without the sign-in.
        called("https://img.test/t/p/w342/7.jpg signed=false")
        picture("asking-discover")
        click("Bay")
        refusal = "Request limit: 5 per 30 days."
        click("Request")
        shown("Request limit: 5 per 30 days.")
        ui.onNodeWithText("Requested ✓").assertDoesNotExist()
        refusal = null
        click("Request")
        shown("Requested ✓")
        gone("Request limit: 5 per 30 days.")
        assertEquals(2, calls.count { it == """POST requests {"kind":"movie","tmdb_id":7,"seasons":[]}""" })
        back()
        shown("Requested ✓")
        click("TV shows")
        // The same id as the film, which was asked for; the show wasn't.
        shown("Dunes")
        ui.onNodeWithText("Requested ✓").assertDoesNotExist()
        click("Dunes")
        shown("Season 3")
        ui.onNodeWithText("Request").assertIsNotEnabled()
        click("Season 3"); click("Season 1")
        picture("asking-show")
        click("Request")
        called("""POST requests {"kind":"series","tmdb_id":7,"seasons":[1,3]}""")
        assertEquals("the lists are kept", 1, calls.count { it == "discover/movie" })

        click("See your requests")
        shown("No indexer found it.")
        shown("No releases")
        ui.onNode(hasSetTextAction()).performTextInput("bay & co")
        ui.onNode(hasText("Search") and SemanticsMatcher.expectValue(androidx.compose.ui.semantics.SemanticsProperties.Role, androidx.compose.ui.semantics.Role.Button)).performClick()
        shown("Estuary · 2020")
        called("requests/search?kind=movie&q=bay%20%26%20co")
        picture("asking-search")
        click("Estuary · 2020")
        shown("In your library")
        ui.onNodeWithText("Request").assertDoesNotExist()
        back()
        shown("Estuary · 2020")
        click("Ebooks")
        gone("Estuary · 2020")
        click("Request book")
        called("""POST requests/books {"kind":"ebooks","title":"bay & co"}""")
        shown("Requested. An administrator will review it.")
        shown("Ebook · Pending")
        picture("asking-requests")

        click("Review everyone's requests")
        shown("Server admin")
        fun find(view: android.view.View): android.webkit.WebView? = view as? android.webkit.WebView
            ?: (view as? android.view.ViewGroup)?.let { group -> (0 until group.childCount).firstNotNullOfOrNull { find(group.getChildAt(it)) } }
        assertEquals("https://home.example.com/requests", ui.runOnIdle { find(ui.activity.window.decorView)?.url })
        click("Done")
        shown("My requests")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteAsksForATitleAndKeepsItsPlace() {
        assumeTrue(isTv)
        admin = true
        arrived = """[{"id":"n1","title":"Harbour","season":2}]"""
        start()
        focused("Movies")
        shown("Available: Harbour · Season 2")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Discover")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Available: Harbour · Season 2")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Dismiss")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        gone("Available: Harbour · Season 2")
        focused("Requests")
        press(KeyEvent.KEYCODE_DPAD_LEFT)
        focused("Discover")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER)
        shown("Dunes")
        focused("TV shows")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Dunes")
        picture("asking-discover")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Season 1")
        press(KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Request")
        picture("asking-show")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        called("""POST requests {"kind":"series","tmdb_id":7,"seasons":[1]}""")
        focused("See your requests")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Movies")
        shown("Old Pier")
        ui.onNodeWithText("Review everyone's requests").assertDoesNotExist()
        ui.onNode(hasSetTextAction()).performTextInput("bay")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Search")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        shown("Bay · 2020")
        focused("Search")
        press(KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Estuary · 2020")
        picture("asking-requests")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Estuary in winter.")
        back()
        focused("Estuary · 2020")
        back()
        focused("See your requests")
        back()
        focused("Dunes")
        back()
        focused("Discover")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteKeepsItsPlaceWhileItMarksAndRates() {
        assumeTrue(isTv)
        start()
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Title")
        shown("Film 1")
        press(KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Film 1")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Thumbs up") // The nearer one.
        press(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_LEFT)
        focused("Watched")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        marked("Watched")
        focused("Watched")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER)
        marked("Favourite")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Thumbs up")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        called("""PUT items/f1/feedback {"signal":"up"}""")
        focused("Thumbs up")
        picture("personal-detail")
        back()
        focused("Film 1")
        back()
        focused("Movies")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteMovesARowToTheTop() {
        assumeTrue(isTv)
        start()
        ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(7)
        click("Preferences")
        focused("Show a Skip button")
        picture("personal-preferences")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_CENTER)
        called("""PATCH profiles/p {"segment_skip":"auto"}""")
        focused("Skip automatically")
        fun on(name: String) = until("the remote isn't on $name") { ui.onAllNodes(isFocused() and hasContentDescription(name)).fetchSemanticsNodes().isNotEmpty() }
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Play the next episode after a countdown")
        var presses = 0
        while (ui.onAllNodes(isFocused() and hasText("Next up")).fetchSemanticsNodes().isEmpty()) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300); assertTrue("never got to Next up", ++presses < 20) }
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        on("Move Next up up")
        for (place in listOf(1, 0)) {
            press(KeyEvent.KEYCODE_DPAD_CENTER)
            until("not at $place") { rails().indexOf("next_up") == place }
            ui.mainClock.advanceTimeBy(300)
            on("Move Next up up")
        }
        picture("personal-rows")
        // Already first: nothing is asked for, and the remote stays.
        val asked = calls.size
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        on("Move Next up up")
        assertEquals(asked, calls.size)
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteWalksTheGridAndComesBack() {
        assumeTrue(isTv)
        start()
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Title")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        shown("Genre")
        picture("find-library")
        // To the last row and past it, without anything below to land on.
        repeat(12) { press(KeyEvent.KEYCODE_DPAD_DOWN); ui.mainClock.advanceTimeBy(300) }
        until("no second page") { "libraries/m/items?sort=title&limit=60&after=f60" in pages() }
        val row = ui.onNode(isFocused()).fetchSemanticsNode().config[androidx.compose.ui.semantics.SemanticsProperties.Text].first { it.text.startsWith("Film") }.text
        picture("find-library-focus")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        picture("find-detail")
        repeat(2) { press(KeyEvent.KEYCODE_DPAD_DOWN) } // Past the marks and ratings.
        focused("A lighthouse keeper’s daughter finds letters that were never sent.")
        back()
        focused(row)
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteChoosesAndClearsAFilter() {
        assumeTrue(isTv)
        start()
        focused("Movies")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        shown("Genre")
        focused("Title")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Unwatched")
        press(KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Type")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("Genre")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("All")
        // The dialog has a window of its own.
        ui.onNode(isFocused() and hasText("All")).performKeyInput { pressKey(androidx.compose.ui.input.key.Key.DirectionDown) }
        focused("Drama")
        ui.onNode(isFocused() and hasText("Drama")).performKeyInput { pressKey(androidx.compose.ui.input.key.Key.DirectionCenter) }
        until("not filtered") { "libraries/m/items?sort=title&genre=Drama&limit=60" in pages() }
        ui.onNodeWithText("Clear").performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.RequestFocus)
        focused("Clear")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Title")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemoteOpensASeasonAndReturnsToIt() {
        assumeTrue(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("tide")
        shown("S1:E2 · Low Tide")
        picture("find-search")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Film 7")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("S1:E2 · Low Tide")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        back()
        focused("S1:E2 · Low Tide")
        // D186: the name over someone's titles opens their page.
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Nora Quill")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Film 8")
        picture("find-person")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("Harbour")
        back()
        focused("Nora Quill")
        press(KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Play")
        repeat(3) { press(KeyEvent.KEYCODE_DPAD_DOWN) }
        focused("Amélie")
        picture("find-cast")
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        focused("Film 8")
        back()
        focused("Amélie")
        back()
        focused("Film 8")
        back()
        focused("Search")
    }

    @Test fun aRecentSearchIsRunAgainAndForgotten() {
        assumeFalse(isTv)
        start()
        click("Search")
        shown("Recent searches")
        picture("recent-searches")
        click("tide")
        shown("Film 7")
        gone("Recent searches")
        assertTrue("typing isn't a search to keep: $calls", calls.none { it.startsWith("POST search/recent") })
        ui.onNode(hasSetTextAction()).performTextReplacement("harbour")
        click("Harbour")
        called("""POST search/recent {"query":"harbour"}""")
        back()
        ui.onNode(hasSetTextAction()).performTextReplacement("")
        shown("harbour")
        ui.onNode(hasContentDescription("Forget harbour")).performClick()
        called("DELETE search/recent/id-7")
        gone("harbour")
        shown("tide")
        click("Clear all")
        called("DELETE search/recent")
        gone("Recent searches")
        back() // A search box left with the cursor in it keeps the next test waiting.
        shown("Movies")
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun theRemotePicksARecentSearch() {
        assumeTrue(isTv)
        start()
        click("Search")
        shown("Recent searches")
        until("not in the search box") { ui.onAllNodes(isFocused() and hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        focused("tide")
        press(KeyEvent.KEYCODE_DPAD_RIGHT)
        focused("✕")
        press(KeyEvent.KEYCODE_DPAD_UP)
        focused("Clear all")
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        until("not on “Forget tide”") { ui.onAllNodes(isFocused() and hasContentDescription("Forget tide")).fetchSemanticsNodes().isNotEmpty() }
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        called("DELETE search/recent/id-4")
        gone("tide")
        until("the remote is nowhere") { ui.onAllNodes(isFocused()).fetchSemanticsNodes().isNotEmpty() }
        picture("recent-searches")
        ui.onNodeWithText("harbour & sons").performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.RequestFocus)
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        shown("No matches for “harbour & sons”.")
        until("not in the search box") { ui.onAllNodes(isFocused() and hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
        back()
        shown("Movies")
    }

    private fun drag(down: Float) = ui.onAllNodes(hasScrollToNodeAction()).onFirst().performTouchInput {
        down(center); repeat(20) { advanceEventTime(16); moveBy(Offset(0f, down / 20)) }; up()
    }

    @Test fun aDragLoadsHomeAgainAndClosesTheKeyboard() {
        assumeFalse(isTv)
        start()
        val before = calls.count { it == "home" }
        drag(800f)
        until("not loaded again") { calls.count { it == "home" } == before + 1 }
        click("Search")
        ui.onNode(hasSetTextAction()).assertIsNotFocused().performClick().assertIsFocused()
        drag(-400f)
        ui.onNode(hasSetTextAction()).assertIsNotFocused()
        // A test that ends in the middle of something stalls the next one.
        click("Home"); shown("Discover")
    }
}
