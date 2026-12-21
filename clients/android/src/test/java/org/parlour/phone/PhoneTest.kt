package org.parlour.phone

import StoppedByAdmin
import android.graphics.Bitmap
import androidx.core.view.drawToBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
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
        val client = OkHttpClient.Builder().addInterceptor { chain ->
            val request = chain.request()
            val result = when (request.url.encodedPath.substringAfter("/api/v1/")) {
                "auth/devices/sign-in" -> if (signed) """{"token":"fixture"}""" else {
                    signed = true
                    """{"profiles":$profiles}"""
                }
                "server/identity" -> """{"server_id":"test"}"""
                "server/addresses" -> "{}"
                "home" -> {
                    check(request.header("Authorization") == "Bearer fixture")
                    """{"libraries":[{"name":"Movies","id":"m","kind":"movies"}],"items":[],"recently_added":[$movie,{"id":"d","kind":"movie","title":"Drift"}]}"""
                }
                "libraries/m/items" -> "[$movie]"
                "items/a" -> """{"id":"a","kind":"movie","title":"Breakwater","year":2025,"overview":"A lighthouse keeper returns to Lake Superior."}"""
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
            ParlourPhone(accounts)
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
        ui.onNodeWithText("Movies").performClick()
        screen("movie · 2025", "library")
        ui.onNodeWithText("Breakwater").performClick()
        screen("Play", "detail")
        repeat(2) { ui.onNodeWithText("Back").performClick() }
        ui.onNode(hasSetTextAction()).performTextInput("Break")
        ui.onNodeWithText("Search").performClick()
        screen("Results for “Break”", "results")
    }
}
