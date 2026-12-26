package org.parlour.phone

import android.content.pm.ActivityInfo.*
import android.security.keystore.KeyGenParameterSpec
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import org.junit.After
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.InputStream
import java.io.OutputStream
import java.security.*
import java.security.cert.Certificate
import java.security.spec.AlgorithmParameterSpec
import java.util.*
import javax.crypto.KeyGenerator
import javax.crypto.KeyGeneratorSpi
import javax.crypto.SecretKey

/** Stands in for Android's own key store, which Robolectric doesn't have. */
private object Keys { val held = mutableMapOf<String, Key>() }
class KeyRing : KeyStoreSpi() {
    override fun engineGetKey(alias: String, password: CharArray?) = Keys.held[alias]
    override fun engineContainsAlias(alias: String) = alias in Keys.held
    override fun engineLoad(stream: InputStream?, password: CharArray?) {}
    override fun engineDeleteEntry(alias: String) { Keys.held -= alias }
    override fun engineAliases(): Enumeration<String> = Collections.enumeration(Keys.held.keys)
    override fun engineSize() = Keys.held.size
    override fun engineIsKeyEntry(alias: String) = alias in Keys.held
    override fun engineIsCertificateEntry(alias: String) = false
    override fun engineGetCertificateChain(alias: String): Array<Certificate>? = null
    override fun engineGetCertificate(alias: String): Certificate? = null
    override fun engineGetCertificateAlias(cert: Certificate): String? = null
    override fun engineGetCreationDate(alias: String) = Date()
    override fun engineSetKeyEntry(alias: String, key: Key, password: CharArray?, chain: Array<out Certificate>?) = error("not used")
    override fun engineSetKeyEntry(alias: String, key: ByteArray, chain: Array<out Certificate>?) = error("not used")
    override fun engineSetCertificateEntry(alias: String, cert: Certificate) = error("not used")
    override fun engineStore(stream: OutputStream?, password: CharArray?) = error("not used")
}
class KeyMaker : KeyGeneratorSpi() {
    private var alias = ""
    override fun engineInit(params: AlgorithmParameterSpec, random: SecureRandom?) { alias = (params as KeyGenParameterSpec).keystoreAlias }
    override fun engineInit(random: SecureRandom?) = error("not used")
    override fun engineInit(size: Int, random: SecureRandom?) = error("not used")
    override fun engineGenerateKey(): SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey().also { Keys.held[alias] = it }
}
private class KeyProvider : Provider("AndroidKeyStore", 1.0, "") {
    init { put("KeyStore.AndroidKeyStore", KeyRing::class.java.name); put("KeyGenerator.AES", KeyMaker::class.java.name) }
}

/** The app as Android starts it. */
@OptIn(ExperimentalTestApi::class, kotlinx.coroutines.ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w960dp-h540dp-land-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StartTest {
    // Before the rule starts the app.
    init { Security.addProvider(KeyProvider()) }
    @After fun noKeys() { Security.removeProvider("AndroidKeyStore"); Keys.held.clear() }

    @get:Rule val ui = createAndroidComposeRule<MainActivity>(kotlinx.coroutines.test.StandardTestDispatcher())

    private fun shown(text: String) = ui.waitUntil(10_000) { ui.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }

    /** Android builds the screen anew for a change the app doesn't take itself, and the film on it ends. */
    @Test fun theScreenStaysWhenARemoteConnectsOrTheLooksChange() {
        val taken = ui.activity.packageManager.getActivityInfo(ui.activity.componentName, 0).configChanges
        val changes = mapOf("a remote or a keyboard connects" to (CONFIG_KEYBOARD or CONFIG_KEYBOARD_HIDDEN or CONFIG_TOUCHSCREEN),
            "a game controller connects" to CONFIG_NAVIGATION, "the dark theme turns on" to CONFIG_UI_MODE,
            "the text or everything gets larger" to (CONFIG_FONT_SCALE or CONFIG_FONT_WEIGHT_ADJUSTMENT or CONFIG_DENSITY),
            "another language" to (CONFIG_LOCALE or CONFIG_LAYOUT_DIRECTION), "a screen with other colours" to CONFIG_COLOR_MODE,
            "the phone turns or folds" to (CONFIG_ORIENTATION or CONFIG_SCREEN_SIZE or CONFIG_SCREEN_LAYOUT or CONFIG_SMALLEST_SCREEN_SIZE))
        assertEquals(emptySet<String>(), changes.filterValues { taken and it != it }.keys)
    }

    @Test fun aLostKeyAsksToSignInAgain() {
        val context = ui.activity.applicationContext
        sealed(context, "servers").edit().putString("https://home.example.com", "{}").commit()
        ui.activityRule.scenario.recreate()
        shown("home.example.com")
        Keys.held.clear()
        ui.activityRule.scenario.recreate()
        shown("Server address")
        ui.onNodeWithText("home.example.com").assertDoesNotExist()
        assertEquals("a new key", emptyList<String>(), Accounts(context).names())
    }
}
