import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.*
import kotlin.test.*

class PhoneTest {
    @Test fun profileSelectionPrecedesAuthenticatedHome() = runTest {
        val phone = Phone { path, body, token ->
            if (path == "home") {
                assertNull(body)
                assertEquals("fixture", token)
                """{"recently_added":[{"id":"v","kind":"movie","title":"Harbour"}],"extra":true}"""
            } else {
                assertEquals("auth/devices/sign-in", path)
                assertNull(token)
                val request = Json.parseToJsonElement(requireNotNull(body)).jsonObject
                if ("profile_id" !in request) {
                    assertFalse("pin" in request)
                    """{"profiles":[{"id":"p","name":"Alex","has_pin":true}]}"""
                } else {
                    assertEquals("p", request["profile_id"]?.jsonPrimitive?.content)
                    assertEquals("0123", request["pin"]?.jsonPrimitive?.content)
                    """{"token":"fixture"}"""
                }
            }
        }
        val viewer = phone.signIn("alex", "sample").single()
        assertFailsWith<IllegalStateException> { phone.home() }
        phone.signIn("alex", "sample", viewer, "0123")
        assertEquals("Harbour", phone.home().recentlyAdded?.single()?.title)
    }

    @Test fun savedServerResumesAndReportsHls() = runTest {
        val record = """{"identity":{"server_id":"abc"},"addresses":{"lan":"https://lan"},"token":"fixture"}"""
        val probes = mutableListOf<String>()
        assertEquals("https://origin", resolvePhone("https://origin", record) {
            probes.add(it)
            if (it.endsWith("lan")) """{"server_id":"wrong"}""" else """{"server_id":"abc"}"""
        })
        assertEquals(listOf("https://lan", "https://origin"), probes)
        val events = mutableListOf<Pair<String, Long>>()
        val phone = Phone { path, body, token ->
            assertEquals("fixture", token)
            when (path) {
                "profiles" -> """[{"id":"p","name":"Alex","has_pin":false}]"""
                "profiles/p/select" -> ""
                "libraries/l/items" -> """[{"id":"v","kind":"movie","title":"Bay"}]"""
                "items/v" -> """{"id":"v","kind":"movie","title":"Bay"}"""
                "items/v/playback-info?client=ios" -> {
                    assertTrue(Json.parseToJsonElement(body!!).jsonObject.getValue("caps").jsonObject.getValue("direct").jsonArray.isEmpty())
                    """{"item_id":"v","file_id":"f","stream_kind":"hls","stream_url":"/api/v1/movie","resume_position_ms":5100,"transcode_id":"t","subtitles":[]}"""
                }
                else -> {
                    val data = Json.parseToJsonElement(body!!).jsonObject
                    assertEquals("t", data["transcode_id"]?.jsonPrimitive?.content)
                    if (events.isNotEmpty()) assertEquals("s", data["session_id"]?.jsonPrimitive?.content)
                    events.add(path to data.getValue("position_ms").jsonPrimitive.long)
                    """{"session_id":"s"}"""
                }
            }
        }
        phone.select(phone.restore(record).single(), "")
        val plan = phone.plan(phone.detail(phone.library("l").single().id).id)
        val session = phone.report(plan, plan.resumePositionMs)
        phone.report(plan, 15100, session)
        phone.report(plan, 16900, session, true)
        assertEquals(listOf("playback/start" to 5100L, "playback/progress" to 15100L, "playback/stopped" to 16900L), events)
    }
}
