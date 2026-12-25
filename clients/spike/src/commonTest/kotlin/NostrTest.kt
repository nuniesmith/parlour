import kotlin.test.*
import kotlinx.serialization.json.*

class NostrTest {
    private val one = "0000000000000000000000000000000000000000000000000000000000000001".unhex()
    private val two = "0000000000000000000000000000000000000000000000000000000000000002".unhex()

    /** From NIP-44's published vectors. */
    @Test fun sealsAsPublished() {
        val sealed = Sealed(one, NostrEvent.key(two)).seal("a", one)
        assertEquals("AgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABee0G5VSK0/9YypIObAtDKfYEAjD35uVkHyB0F4DwrcNaCXlCWZKaArsGrY6M9wnuTMxWfp1RTN9Xga8no+kF5Vsb", sealed)
        assertEquals("a", Sealed(two, NostrEvent.key(one)).open(sealed))
    }

    @Test fun refusesWhatWasChanged() {
        val mine = Sealed(one, NostrEvent.key(two))
        val sealed = mine.seal("""{"method":"pay_invoice"}""", two)
        assertFails { mine.open(sealed.replaceRange(60, 61, if (sealed[60] == 'A') "B" else "A")) }
        assertFails { Sealed(one, NostrEvent.key(one)).open(sealed) }
    }

    @Test fun believesOnlyTheRightSigner() {
        val event = NostrEvent.signed(one, 1_700_000_000, 23195, listOf(listOf("e", "ab")), "say \"hi\"\nü", two)
        val author = NostrEvent.key(one)
        assertEquals(event, NostrEvent.read(event.json, author))
        assertNull(NostrEvent.read(event.json, NostrEvent.key(two)))
        assertNull(NostrEvent.read(JsonObject(event.json + ("content" to JsonPrimitive("changed"))), author))
        assertNull(NostrEvent.read(JsonObject(event.json + ("sig" to JsonPrimitive("00".repeat(64)))), author))
        assertNull(NostrEvent.read(JsonPrimitive("nonsense"), author))
    }
}
