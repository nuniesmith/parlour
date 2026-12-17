import kotlin.test.Test
import kotlin.test.assertEquals

class ShelvesTest {
    @Test fun readsServerFieldsAndSkipsUnprojectedShelves() {
        val shelves = readShelves("""{"continue_listening":[],"recently_added":[
            {"id":"a","title":"First","duration_ms":4321987654,"authors":[],"year":2025}],"discover":[]}""")
        assertEquals(4321987654L, shelves.recentlyAdded.single().durationMs)
    }
}
