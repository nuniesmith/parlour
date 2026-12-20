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
}
