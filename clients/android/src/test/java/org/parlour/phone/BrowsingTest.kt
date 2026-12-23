package org.parlour.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.core.view.drawToBitmap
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

    private fun answer(url: HttpUrl): String {
        val path = url.encodedPath.substringAfter("/api/v1/")
        return when {
            path == "server/identity" -> """{"server_id":"test"}"""
            path == "profiles" -> """[{"id":"p","name":"Alex","has_pin":false}]"""
            path == "home" -> """{"libraries":[{"name":"Movies","id":"m","kind":"movies"},{"name":"Books","id":"b","kind":"audiobooks"}],"next_up":[$episode],"recently_added":[${film(1)},${film(2)}]}"""
            path == "libraries/m/filters" -> """{"kinds":["movie","series"],"genres":["Drama","Sci-Fi & Fantasy"],"ratings":["PG"],"years":[2024,1999]}"""
            path == "libraries/m/items" -> {
                val from = url.queryParameter("after")?.drop(1)?.toInt()?.plus(1) ?: 1
                (from..minOf(from + 59, 130)).joinToString(",", "[", "]") { film(it) }
            }
            path == "search" -> if (url.queryParameter("q") == "harbour & sons") """{"items":[],"podcasts":[{"id":"x","title":"Harbour"}]}"""
                else """{"items":[${film(7)}],"episodes":[$episode],"people":[{"id":"n","name":"Nora Quill","items":[${film(8)}]}]}"""
            path == "items/s1" -> """{"id":"s1","kind":"season","title":"Season 1","children":[$episode]}"""
            path == "items/h" -> """{"id":"h","kind":"series","title":"Harbour","has_poster":true,"children":[{"id":"s1","kind":"season","title":"Season 1"}]}"""
            path == "items/e2" -> """{"id":"e2","kind":"episode","title":"Low Tide","season_number":1,"episode_number":2}"""
            path.startsWith("items/") -> film(path.substringAfter("items/f").toInt()).dropLast(1) + ""","overview":"A lighthouse keeper’s daughter finds letters that were never sent.",
                "genres":["Drama","Mystery"],"content_rating":"PG-13","vote_average":7.96,"files":[{"id":"x","duration_ms":6120000}],
                "images":[{"kind":"backdrop","path":"/a.jpg"}],"cast":[{"name":"Nora Quill","character_name":"Amélie"},{"name":"Tom Reed"}],"similar":[${film(9)}]}"""
            else -> "{}"
        }
    }

    private fun start() {
        // Dialogs too: each has a window of its own.
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().setInTouchMode(!isTv)
        val client = OkHttpClient.Builder().addInterceptor { chain ->
            val url = chain.request().url
            val path = url.encodedPath.substringAfter("/api/v1/")
            if ("artwork" !in path) calls += path + url.encodedQuery?.let { "?$it" }.orEmpty()
            val body = if ("artwork" in path) picture.toResponseBody() else answer(url).toResponseBody()
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(if (path in broken) 500 else 200).message("").body(body).build()
        }.build()
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("browsing", 0)
        store.edit().putString("https://home.example.com", """{"identity":{"server_id":"test"},"addresses":{},"token":"t","admin":false}""").commit()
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
    private fun focused(text: String) = until("“$text” has no focus") {
        ui.onAllNodes(isFocused() and (hasText(text) or hasAnyDescendant(hasText(text)))).fetchSemanticsNodes().isNotEmpty()
    }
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
        click("Clear")
        until("not cleared") { "libraries/m/items?sort=year&limit=60" in pages() }
    }

    @Test fun searchFindsTitlesEpisodesAndPeople() {
        assumeFalse(isTv)
        start()
        click("Search")
        ui.onNode(hasSetTextAction()).performTextInput("harbour & sons")
        shown("No titles or people match “harbour & sons”.")
        assertTrue("$calls", "search?q=harbour%20%26%20sons" in calls)
        ui.onNode(hasSetTextAction()).performTextReplacement("tide")
        for (text in listOf("Film 7", "S1:E2 · Low Tide", "Nora Quill", "Film 8")) shown(text)
        picture("find-search")
        // The show names an episode opened from here, though its own answer doesn't.
        ui.onNodeWithText("S1:E2 · Low Tide").performClick()
        shown("Play")
        ui.onNodeWithText("Harbour").assertIsDisplayed()
        back()
        shown("tide")
        click("Film 7")
        shown("1907 · PG-13 · ★ 8.0 · 1h 42m")
        picture("find-detail")
        for (text in listOf("Drama, Mystery", "Amélie", "More like this")) ui.onNodeWithText(text).assertExists()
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
        press(KeyEvent.KEYCODE_DPAD_DOWN)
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
        back()
        focused("Search")
    }
}
