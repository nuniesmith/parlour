import parlour.api.ServerAddresses
import parlour.api.ServerIdentity

// The caller probes public identity without credentials. A matching ID
// groups addresses; it does not replace transport trust or authorize login.
class Server(val identity: ServerIdentity, addresses: ServerAddresses, initial: String) {
    private val origins = listOfNotNull(addresses.lan, addresses.tailnet, addresses.`public`, initial)
        .map { it.trim().trimEnd('/') }.filter { it.isNotEmpty() }.distinct()

    suspend fun resolve(failed: Set<String> = emptySet(), probe: suspend (String) -> ServerIdentity?): String? {
        val skip = failed.map { it.trimEnd('/') }
        return origins.firstOrNull { it !in skip && probe(it) == identity }
    }
}
