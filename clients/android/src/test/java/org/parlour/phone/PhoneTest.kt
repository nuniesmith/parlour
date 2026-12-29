package org.parlour.phone

import StoppedByAdmin
import android.graphics.Bitmap
import android.net.Uri
import android.view.View
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import androidx.core.view.children
import androidx.core.view.drawToBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w390dp-h820dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PhoneTest {
    @get:Rule val ui = createAndroidComposeRule<androidx.activity.ComponentActivity>()

    private fun screen(label: String, file: String) {
        ui.waitUntil(10000) { ui.onAllNodesWithText(label).fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText(label).assertIsDisplayed()
        val image = ui.runOnIdle { ui.activity.window.decorView.drawToBitmap() }
        File("build/$file.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test fun signInBrowseAndSearch() = browse(false)

    @Test fun stoppedPlaybackOnlyOffersExit() {
        var exited = false
        ui.setContent { AdminStopNotice { exited = true } }
        screen("Playback was stopped by an administrator.", "admin-stop-${BuildConfig.FLAVOR}")
        ui.onNodeWithText("Retry").assertDoesNotExist()
        ui.onNodeWithText("Done").performClick()
        ui.runOnIdle { org.junit.Assert.assertTrue(exited) }
    }

    private fun web(): WebView = ui.runOnIdle {
        fun find(view: View): WebView? = view as? WebView ?: (view as? ViewGroup)?.children?.firstNotNullOfOrNull(::find)
        requireNotNull(find(ui.activity.window.decorView))
    }

    @Test fun theWebAdminReturnsAfterItsSignInAndStaysOnItsServer() {
        org.junit.Assume.assumeFalse(isTv)
        var closed = false
        ui.setContent { Admin("https://media.example.com") { closed = true } }
        val web = web()
        fun at(path: String) = ui.runOnIdle { web.webViewClient.doUpdateVisitedHistory(web, "https://media.example.com$path", false) }
        ui.runOnIdle { web.loadUrl("https://media.example.com/") }
        at("/")
        assertEquals("the web's Home is allowed", "https://media.example.com/", web.url)
        at("/login"); at("/profiles"); at("/")
        assertEquals("https://media.example.com/admin", web.url)

        fun leaves(url: String) = ui.runOnIdle { web.webViewClient.shouldOverrideUrlLoading(web, object : WebResourceRequest {
            override fun getUrl() = Uri.parse(url)
            override fun isForMainFrame() = true
            override fun isRedirect() = false
            override fun hasGesture() = true
            override fun getMethod() = "GET"
            override fun getRequestHeaders() = emptyMap<String, String>()
        }) }
        assertFalse(leaves("https://media.example.com:443/admin/jobs"))
        for (other in listOf("https://media.example.com.evil.test/", "https://media.example.com:8443/", "http://media.example.com/", "intent://x")) assertTrue(other, leaves(other))
        // One page back, then out; from the sign-in, straight out.
        fun back() = ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
        ui.runOnIdle { repeat(3) { org.robolectric.Shadows.shadowOf(web).pushEntryToHistory("https://media.example.com/admin/$it") } }
        back()
        ui.runOnIdle { assertFalse(closed); assertTrue(web.canGoBack()) }
        at("/login")
        back()
        ui.runOnIdle { assertTrue(closed) }
    }

    @Test fun onlyAdminAccountsAreOfferedTheWebAdmin() {
        val store = RuntimeEnvironment.getApplication().getSharedPreferences("roles", 0)
        store.edit().putString("old", """{"token":"t"}""").putString("user", """{"token":"t","admin":false}""").commit()
        val accounts = Accounts(store)
        assertTrue("saved before the role was kept", accounts.admin("old"))
        assertFalse(accounts.admin("user"))
    }

    @Test fun aRefusedDownloadOpensNoFile() = kotlinx.coroutines.runBlocking<Unit> {
        var status = 200
        val client = OkHttpClient.Builder().addInterceptor { chain ->
            assertEquals("s=1", chain.request().header("Cookie"))
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1).code(status).message("").body("zip".toResponseBody()).build()
        }.build()
        val file = java.io.ByteArrayOutputStream()
        download("https://example.org/a.zip", "s=1", client) { file }
        assertEquals("zip", file.toString())
        status = 302
        try { download("https://example.org/a.zip", "s=1", client) { error("opened") }; org.junit.Assert.fail() }
        catch (e: HttpFailure) { assertEquals(302, e.status) }
    }

    @Test fun onlyProgressConflictMeansAdminStop() {
        val client = OkHttpClient.Builder().addInterceptor { chain ->
            Response.Builder().request(chain.request()).protocol(Protocol.HTTP_1_1)
                .code(409).message("Conflict").body("".toResponseBody()).build()
        }.build()
        val api = Connection("https://example.org", client = client)
        org.junit.Assert.assertThrows(StoppedByAdmin::class.java) {
            kotlinx.coroutines.runBlocking { api.bytes("playback/progress") }
        }
        org.junit.Assert.assertThrows(HttpFailure::class.java) {
            kotlinx.coroutines.runBlocking { api.bytes("playback/start") }
        }
    }

    @Test @Config(qualifiers = "w960dp-h540dp-land-mdpi")
    fun remoteNavigation() {
        org.junit.Assume.assumeTrue(isTv)
        browse(true)
    }

    @OptIn(ExperimentalTestApi::class, androidx.compose.ui.ExperimentalComposeUiApi::class)
    private fun browse(remote: Boolean) {
        val movie = """{"id":"a","kind":"movie","title":"Breakwater","year":2025}"""
        val profiles = """[{"id":"b","name":"Alex","has_pin":false},{"id":"c","name":"Family","has_pin":true}]"""
        var signed = false
        val client = OkHttpClient.Builder().addInterceptor(noPhone).addInterceptor { chain ->
            val request = chain.request()
            val result = when (request.url.encodedPath.substringAfter("/api/v1/")) {
                "auth/devices/sign-in" -> if (signed) """{"token":"fixture","user":{"id":"u","username":"alex","is_admin":false}}""" else {
                    signed = true
                    """{"user":{"id":"u","username":"alex","is_admin":true},"profiles":$profiles}"""
                }
                "server/identity" -> """{"server_id":"test"}"""
                "server/addresses", "feedback" -> "{}"
                "auth/me" -> """{"active_profile":{"id":"b","name":"Alex","has_pin":false}}"""
                "recommendations", "requests/notifications" -> "[]"
                "home" -> {
                    check(request.header("Authorization") == "Bearer fixture")
                    """{"libraries":[{"name":"Movies","id":"m","kind":"movies"}],"items":[],"recently_added":[$movie,{"id":"d","kind":"movie","title":"Drift"}]}"""
                }
                "libraries/m/items" -> "[$movie]"
                "libraries/m/filters" -> """{"kinds":["movie"],"genres":["Drama"],"ratings":[],"years":[2025]}"""
                "items/a" -> """{"id":"a","kind":"movie","title":"Breakwater","year":2025,"overview":"A lighthouse keeper returns to Lake Superior."}"""
                "podcasts/transcript-search" -> "[]"
                "search" -> """{"items":[$movie]}"""
                else -> error("Unexpected route")
            }
            Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(200).message("OK")
                .body(result.toResponseBody()).build()
        }.build()
        val accounts = Accounts(RuntimeEnvironment.getApplication().getSharedPreferences("test", 0), client)
        ui.setContent {
            val input = androidx.compose.ui.platform.LocalInputModeManager.current
            androidx.compose.runtime.LaunchedEffect(remote) {
                if (remote) input.requestInputMode(androidx.compose.ui.input.InputMode.Keyboard)
            }
            ParlourPhone(accounts, Listening(RuntimeEnvironment.getApplication()))
        }
        screen("Sign in", if (remote) "tv-connect" else "connect")
        val fields = ui.onAllNodes(hasSetTextAction())
        fields[0].performTextInput("https://media.example.com")
        fields[1].performTextInput("alex")
        fields[2].performTextInput("sample")
        fun press(key: Key) = ui.onNode(isFocused()).performKeyInput { pressKey(key) }
        if (remote) {
            fields[2].assertIsFocused()
            press(Key.DirectionDown)
            ui.onNodeWithText("Sign in").assertIsFocused()
            press(Key.DirectionCenter)
            screen("Alex", "tv-profiles")
            ui.onNodeWithText("Alex").assertIsFocused()
            press(Key.DirectionCenter)
            screen("Movies", "tv-home")
            ui.onNodeWithText("No titles found.").assertDoesNotExist()
            ui.onNodeWithText("Settings").assertDoesNotExist()
            ui.onNodeWithText("Movies").assertIsFocused()
            press(Key.DirectionDown)
            screen("Breakwater", "tv-first")
            press(Key.DirectionRight)
            ui.onNodeWithText("Drift").assertIsFocused()
            screen("Drift", "tv-shelf")
            press(Key.DirectionLeft)
            press(Key.DirectionCenter)
            screen("Play", "tv-detail")
            ui.onNodeWithText("Play").assertIsFocused()
            ui.runOnIdle { ui.activity.onBackPressedDispatcher.onBackPressed() }
            ui.onNodeWithText("Breakwater").assertIsFocused()
            return
        }
        ui.onNodeWithText("Sign in").performClick()
        screen("Alex", "profiles")
        ui.onNodeWithText("Alex").performClick()
        screen("Movies", "home")
        ui.onNodeWithText("No titles found.").assertDoesNotExist()
        if (!isTv) {
            ui.onNodeWithText("Settings").performClick()
            ui.onAllNodes(hasScrollToNodeAction()).onFirst().performScrollToIndex(4)
            ui.onNodeWithText("Dashboard").performClick()
            screen("Server admin", "admin")
            org.junit.Assert.assertEquals("https://media.example.com/admin", web().url)
            ui.onNodeWithText("Done").performClick()
            ui.onNodeWithText("Home").performClick()
        }
        ui.onNodeWithText("Movies").performClick()
        screen("2025", "library")
        // A TV's cards take keys, not touches.
        ui.onNodeWithText("Breakwater").performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick)
        screen("Play", "detail")
        repeat(2) { ui.onNodeWithText("Back").performClick() }
        ui.onNodeWithText("Search").performClick()
        ui.onNode(hasSetTextAction()).performTextInput("Break")
        screen("Breakwater", "results")
    }
}
