import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.Json
import kotlin.test.*
import parlour.api.ServerAddresses
import parlour.api.ServerIdentity

class ServerTest {
    private val identity = Json.decodeFromString<ServerIdentity>("""{"server_id":"home"}""")
    private val addresses = Json.decodeFromString<ServerAddresses>(
        """{"lan":"https://lan/","tailnet":"https://mesh","public":"https://public"}"""
    )
    private val server = Server(identity, addresses, "https://public/")

    @Test fun prefersLanAndSkipsFailedOrigin() = runTest {
        assertEquals("https://lan", server.resolve { identity })
        assertEquals("https://mesh", server.resolve(setOf("https://lan/")) { identity })
        assertEquals("https://public", server.resolve(setOf("https://lan", "https://mesh")) { identity })
    }

    @Test fun skipsMismatchesAndUnreachableServers() = runTest {
        val seen = mutableListOf<String>()
        assertNull(server.resolve {
            seen.add(it)
            if (it == "https://mesh") ServerIdentity("elsewhere") else null
        })
        assertEquals(listOf("https://lan", "https://mesh", "https://public"), seen)
    }

    @Test fun unsetAddressesKeepTheOriginal() = runTest {
        val empty = Json.decodeFromString<ServerAddresses>("""{"lan":null,"tailnet":null,"public":null}""")
        assertEquals("https://first", Server(identity, empty, "https://first").resolve { identity })
    }
}
