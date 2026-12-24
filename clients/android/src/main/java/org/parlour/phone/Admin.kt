package org.parlour.phone

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.net.http.SslError
import android.provider.DocumentsContract
import android.webkit.*
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.*
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.io.IOException

/** Drops the web admin's sign-in, for every server: it may have been opened on
 *  another of this one's addresses. */
internal fun forgetAdmin() {
    CookieManager.getInstance().run { removeAllCookies(null); flush() }
    WebStorage.getInstance().deleteAllData()
}

/** Keeps the web view on one server's pages, and on [start] after signing in. */
internal class AdminPages(private val base: String, private val start: String, private val failed: () -> Unit, private val gone: () -> Unit) : WebViewClient() {
    private val origin = base.toHttpUrlOrNull()
    /** On the web's sign-in. Going back from there only leads to it again. */
    var signingIn = false
        private set
    private var signedIn = false

    fun open(web: WebView) = web.loadUrl("$base$start")

    fun ours(url: String?) = url?.toHttpUrlOrNull()
        ?.let { it.scheme == origin?.scheme && it.host == origin?.host && it.port == origin?.port } == true

    // Links that ask for a new window come here too.
    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
        if (!request.isForMainFrame || ours(request.url.toString())) return false
        if (request.url.scheme in listOf("http", "https")) try {
            view.context.startActivity(Intent(Intent.ACTION_VIEW, request.url))
        } catch (_: ActivityNotFoundException) { /* No browser to open it. */ }
        return true
    }

    // The web signs in, asks for a profile and then opens Home, without loading a page.
    override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
        val path = url.toHttpUrlOrNull()?.encodedPath
        val before = signingIn
        signingIn = path == "/login" || path == "/profiles"
        if (path == "/" && before) { signedIn = true; open(view) }
    }

    override fun onPageFinished(view: WebView, url: String) {
        // Back then closes the screen instead of returning to the sign-in.
        if (signedIn && url.toHttpUrlOrNull()?.encodedPath?.startsWith(start.substringBefore('?')) == true) { signedIn = false; view.clearHistory() }
    }

    override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
        if (request.isForMainFrame) failed()
    }

    override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) { handler.cancel(); failed() }

    // Unhandled, this ends the whole app.
    override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean { gone(); return true }
}

/** D120: the server's web admin inside the app. The phone's device token is
 *  never an admin (D57), so this keeps the web's own session cookie, which
 *  the web's Sign out ends. [start]: the page to open. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
internal fun Admin(base: String, start: String = "/admin", close: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val background = MaterialTheme.colorScheme.background
    var failed by remember { mutableStateOf(false) }
    var notice by remember { mutableStateOf<String?>(null) }
    var saving by remember { mutableStateOf<Job?>(null) }
    var wanted by remember { mutableStateOf<String?>(null) }
    var upload by remember { mutableStateOf<ValueCallback<Array<Uri>>?>(null) }
    val pages = remember(base) { AdminPages(base, start, { failed = true }, close) }

    // Every picker must be answered, or the page can't open another.
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { file ->
        upload?.onReceiveValue(file?.let { arrayOf(it) })
        upload = null
    }
    // This type keeps the suggested name as it is.
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { file ->
        val url = wanted
        wanted = null
        if (file != null && url != null) saving = scope.launch {
            notice = "Saving the file. Keep this screen open."
            notice = try { saveFile(context, url, file); "File saved." }
                catch (e: CancellationException) { throw e }
                catch (_: Exception) { "Could not download the file. Try again." }
                finally { saving = null }
        }
    }
    val web = remember(base) { WebView(context).apply {
        setBackgroundColor(background.toArgb())
        settings.javaScriptEnabled = true
        settings.domStorageEnabled = true
        webViewClient = pages
        // Without a chrome client, every confirm() on the admin pages answers no.
        webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(view: WebView, chosen: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                upload?.onReceiveValue(null)
                upload = chosen
                // Any type: phones don't know .opml or .m3u, and the server checks the file.
                return try { pick.launch("*/*"); true } catch (_: ActivityNotFoundException) { upload = null; false }
            }
        }
        setDownloadListener { url, _, disposition, type, _ ->
            if (!pages.ours(url)) return@setDownloadListener
            if (saving != null) { notice = "Another file is still being saved."; return@setDownloadListener }
            wanted = url
            try { save.launch(URLUtil.guessFileName(url, disposition, type)) }
            catch (_: ActivityNotFoundException) { wanted = null; notice = "This phone has no app to save files with." }
        }
        pages.open(this)
    } }

    BackHandler { if (web.canGoBack() && !pages.signingIn) { failed = false; web.goBack() } else close() }
    Column(Modifier.fillMaxSize().safeDrawingPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            TextButton(close) { Text("Done") }
            Text("Server admin", Modifier.weight(1f).padding(horizontal = 8.dp), style = MaterialTheme.typography.titleMedium)
            TextButton({ failed = false; if (web.url == null) pages.open(web) else web.reload() }) { Text("Refresh") }
        }
        if (saving != null) LinearProgressIndicator(Modifier.fillMaxWidth())
        notice?.let { Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(it, Modifier.weight(1f))
            if (saving == null) TextButton({ notice = null }) { Text("OK") }
        } }
        Box(Modifier.fillMaxSize()) {
            AndroidView({ web }, Modifier.fillMaxSize(), onRelease = { CookieManager.getInstance().flush(); it.destroy() })
            // Over the web view's own error page.
            if (failed) Box(Modifier.fillMaxSize().background(background).padding(18.dp)) {
                Text("Could not reach Parlour. Check the connection and refresh.", color = MaterialTheme.colorScheme.error)
            }
        }
    }
}

/** Downloads [url] with the web admin's sign-in into [file], or leaves no file. */
private suspend fun saveFile(context: Context, url: String, file: Uri) {
    try {
        download(url, CookieManager.getInstance().getCookie(url)) {
            context.contentResolver.openOutputStream(file) ?: throw IOException()
        }
    } catch (e: Exception) {
        withContext(NonCancellable + Dispatchers.IO) { runCatching { DocumentsContract.deleteDocument(context.contentResolver, file) } }
        throw e
    }
}
