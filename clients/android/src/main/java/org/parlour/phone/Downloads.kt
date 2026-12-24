package org.parlour.phone

import KeptFiles
import SPARE
import android.app.DownloadManager
import android.content.Context
import android.net.ConnectivityManager
import android.net.Uri
import kotlinx.coroutines.*
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** The download folder, and the transfers into it. Android's download manager
 *  runs those, so they go on while the phone is locked or the app is gone.
 *  It can only write to shared storage. Small files are copied from there into
 *  the app's own folder; one over [large] bytes stays, or it would need twice
 *  its size (D144). */
internal class Downloads(context: Context, private val pause: Long = 500, private val large: Long = SPARE) : KeptFiles {
    /** [name]: the file the download manager writes, which is checked before it counts. */
    private class Transfer(val id: Long, val sha256: String, val name: String) { @Volatile var bytes = 0L }

    private val context = context.applicationContext
    val root = File(this.context.filesDir, "downloads").apply { mkdirs() }
    private val manager = this.context.getSystemService(DownloadManager::class.java)
    private val notes = this.context.getSharedPreferences("transfers", Context.MODE_PRIVATE)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val running: MutableMap<String, Transfer> = ConcurrentHashMap()
    private var following: Job? = null

    init {
        notes.all.forEach { (path, note) ->
            val (id, sha256, name) = (note as String).split('\n')
            running[path] = Transfer(id.toLong(), sha256, name)
        }
        follow()
    }

    override fun folders() = root.list().orEmpty().sorted()
    override fun read(path: String) = try { File(root, path).readText() } catch (_: IOException) { null }
    override fun has(path: String) = file(path).exists()

    /** Where [path] is, whichever folder holds it. */
    fun file(path: String) = File(root, path).let { own -> if (own.exists()) own else outside(path)?.takeIf { it.exists() } ?: own }
    private fun outside(path: String) = context.getExternalFilesDir(null)?.let { File(it, "kept/$path") }

    override fun write(path: String, text: String?): Boolean {
        val file = File(root, path)
        if (text == null) { outside(path)?.deleteRecursively(); return file.deleteRecursively() }
        return try {
            file.parentFile!!.mkdirs()
            // Whole or not at all, even when Android stops the app here.
            val next = File("$file.new")
            next.writeText(text)
            next.renameTo(file)
        } catch (_: IOException) { false }
    }

    @Synchronized override fun fetch(path: String, url: String, sha256: String, wifi: Boolean) {
        if (path in running) return
        val name = UUID.randomUUID().toString()
        val id = try {
            manager.enqueue(DownloadManager.Request(Uri.parse(url)).setTitle("Parlour").setDescription("Downloading for offline listening").setAllowedOverMetered(!wifi)
                .setDestinationInExternalFilesDir(context, null, name))
        } catch (_: IllegalStateException) { return } // The shared storage is away. It is tried again.
        running[path] = Transfer(id, sha256, name)
        notes.edit().putString(path, "$id\n$sha256\n$name").apply()
        follow()
    }

    override fun metered() = context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered

    override fun free() = root.usableSpace

    override fun arrived(path: String) = running[path]?.bytes ?: -1

    @Synchronized override fun cancel(folder: String) = running.keys.filter { it.startsWith("$folder/") }.forEach { end(it) }

    override fun whenReady(done: () -> Unit) = done()

    @Synchronized private fun end(path: String) {
        val transfer = running.remove(path) ?: return
        notes.edit().remove(path).apply()
        manager.remove(transfer.id)
        file(transfer).delete()
    }

    private fun file(transfer: Transfer) = File(context.getExternalFilesDir(null), transfer.name)

    @Synchronized private fun follow() {
        if (following?.isActive == true || running.isEmpty()) return
        following = scope.launch {
            while (true) {
                look()
                if (rest()) return@launch
                delay(pause)
            }
        }
    }

    /** Whether there is nothing left to follow. Under the same lock as [fetch], so a new one isn't missed. */
    @Synchronized private fun rest() = running.isEmpty().also { if (it) following = null }

    private fun look() {
        // Not toMap(): it fails when the last one is cancelled meanwhile.
        val all = HashMap(running)
        if (all.isEmpty()) return
        val states = mutableMapOf<Long, Int>()
        manager.query(DownloadManager.Query().setFilterById(*all.values.map { it.id }.toLongArray())).use { rows ->
            while (rows.moveToNext()) {
                val id = rows.getLong(rows.getColumnIndexOrThrow(DownloadManager.COLUMN_ID))
                states[id] = rows.getInt(rows.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS))
                all.values.find { it.id == id }?.bytes = rows.getLong(rows.getColumnIndexOrThrow(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR)).coerceAtLeast(0)
            }
        }
        all.forEach { (path, transfer) -> when (states[transfer.id]) {
            DownloadManager.STATUS_SUCCESSFUL -> take(path, transfer)
            // Null: someone cancelled it in Android's own list.
            DownloadManager.STATUS_FAILED, null -> settle(path, transfer, null)
            else -> {}
        } }
    }

    /** Keeps a finished transfer only when its SHA-256 matches. */
    private fun take(path: String, transfer: Transfer) {
        val arrived = file(transfer)
        if (arrived.length() > large) {
            val whole = try { digest(arrived) == transfer.sha256 } catch (_: IOException) { false }
            return settle(path, transfer, arrived.takeIf { whole }, outside(path))
        }
        val part = File(root, "$path.part")
        val whole = try {
            part.outputStream().use { digest(arrived, it) } == transfer.sha256
        } catch (_: IOException) { false } // Out of space, or the download was removed with its folder.
        settle(path, transfer, part.takeIf { whole }, File(root, path))
        part.delete()
    }

    /** The SHA-256 of [file], which is copied [into] another on the way. */
    private fun digest(file: File, into: OutputStream? = null): String {
        val hash = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { from ->
            val piece = ByteArray(1 shl 16)
            while (true) {
                val size = from.read(piece)
                if (size < 0) break
                hash.update(piece, 0, size)
                into?.write(piece, 0, size)
            }
        }
        return hash.digest().joinToString("") { "%02x".format(it) }
    }

    @Synchronized private fun settle(path: String, transfer: Transfer, whole: File?, to: File? = null) {
        // Cancelled meanwhile, and perhaps asked for again.
        if (running[path] !== transfer) return
        if (whole != null && to != null) { to.parentFile!!.mkdirs(); whole.renameTo(to) }
        end(path)
    }

    companion object {
        private var one: Downloads? = null
        fun of(context: Context) = one ?: Downloads(context).also { one = it }
    }
}
