import kotlinx.serialization.json.*
import parlour.api.Browse
import parlour.api.Login
import parlour.api.Viewer

private val phoneWire = Json { ignoreUnknownKeys = true }

class Phone(private val send: suspend (String, String?, String?) -> String) {
    private var token: String? = null

    suspend fun signIn(username: String, password: String, viewer: Viewer? = null, pin: String = ""): List<Viewer> {
        val body = buildJsonObject {
            put("username", username.trim())
            put("password", password)
            put("label", "Parlour iOS")
            viewer?.let {
                put("profile_id", it.id)
                if (it.hasPin) put("pin", pin)
            }
        }
        val result = phoneWire.decodeFromString<Login>(send("auth/devices/sign-in", body.toString(), null))
        if (viewer == null) return requireNotNull(result.profiles)
        token = requireNotNull(result.token).also { require(it.isNotBlank()) }
        return emptyList()
    }

    suspend fun home() = phoneWire.decodeFromString<Browse>(send("home", null, checkNotNull(token)))
}
