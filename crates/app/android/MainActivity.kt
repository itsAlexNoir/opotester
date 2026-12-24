package dev.dioxus.main

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.view.WindowManager
import androidx.activity.OnBackPressedCallback
import androidx.annotation.Keep
import java.io.File
import java.io.FileOutputStream

typealias BuildConfig = es.opotester.app.BuildConfig

/**
 * The only Android-specific code of OpoTester. Rust calls the `@Keep` methods through JNI and gets
 * answers through the `native*` functions below (implemented in `platform/android.rs`).
 *
 * Files the user picks are copied into the app's cache folder, so Rust only ever sees plain paths.
 */
@Keep
class MainActivity : WryActivity() {
    override val handleBackNavigation: Boolean = false

    private var pickId = 0
    private var pickDir = ""
    private val saveTargets = HashMap<Int, Uri>()
    private var saveId = 0

    override fun onCreate(savedInstanceState: android.os.Bundle?) {
        super.onCreate(savedInstanceState)
        // Back goes to Rust, which decides between "previous screen" and "leave the app".
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                nativeBack()
            }
        })
    }

    @Keep fun dataDirPath(): String = filesDir.absolutePath

    @Keep fun cacheDirPath(): String = cacheDir.absolutePath

    @Keep fun keepScreenOn(on: Boolean) {
        runOnUiThread {
            if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    @Keep fun leaveApp() {
        runOnUiThread { moveTaskToBack(true) }
    }

    /** Opens the system file picker; the chosen files are copied into [destDir]. */
    @Keep fun pickFiles(id: Int, multiple: Boolean, destDir: String) {
        runOnUiThread {
            pickId = id
            pickDir = destDir
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "*/*" // Android has no reliable MIME type for .md or .db: Rust checks the names
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
            }
            try {
                startActivityForResult(intent, REQUEST_PICK)
            } catch (e: Exception) {
                nativeReply(id, KIND_ERROR, null, null, "No se pudo abrir el selector de archivos: ${e.message}")
            }
        }
    }

    /** Opens the system "save as" screen. The answer carries the display name of the target. */
    @Keep fun chooseSaveLocation(id: Int, name: String, mime: String) {
        runOnUiThread {
            saveId = id
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = mime
                putExtra(Intent.EXTRA_TITLE, name)
            }
            try {
                startActivityForResult(intent, REQUEST_SAVE)
            } catch (e: Exception) {
                nativeReply(id, KIND_ERROR, null, null, "No se pudo abrir el selector de destino: ${e.message}")
            }
        }
    }

    /** Copies [source] (a file Rust wrote) to the place chosen for request [id]. Null means success. */
    @Keep fun copyToSaved(id: Int, source: String): String? {
        val uri = saveTargets.remove(id) ?: return "no hay destino elegido"
        return try {
            contentResolver.openOutputStream(uri, "wt").use { out ->
                if (out == null) return "no se pudo abrir el destino"
                File(source).inputStream().use { it.copyTo(out) }
            }
            null
        } catch (e: Exception) {
            e.message ?: e.toString()
        }
    }

    @Deprecated("The platform still delivers file picker results here")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        when (requestCode) {
            REQUEST_PICK -> {
                val id = pickId
                if (resultCode != Activity.RESULT_OK || data == null) {
                    nativeReply(id, KIND_CANCELLED, null, null, null)
                    return
                }
                val uris = ArrayList<Uri>()
                data.clipData?.let { clip -> for (i in 0 until clip.itemCount) uris.add(clip.getItemAt(i).uri) }
                data.data?.let { if (uris.isEmpty()) uris.add(it) }
                val dest = pickDir
                // Copying can take a while for a big PDF: not on the UI thread.
                Thread {
                    try {
                        val names = ArrayList<String>()
                        val paths = ArrayList<String>()
                        File(dest).mkdirs()
                        for (uri in uris) {
                            val name = displayName(uri)
                            val target = uniqueFile(File(dest), name)
                            contentResolver.openInputStream(uri).use { input ->
                                if (input == null) throw IllegalStateException("no se pudo leer $name")
                                FileOutputStream(target).use { input.copyTo(it) }
                            }
                            names.add(name)
                            paths.add(target.absolutePath)
                        }
                        nativeReply(id, KIND_FILES, names.toTypedArray(), paths.toTypedArray(), null)
                    } catch (e: Exception) {
                        nativeReply(id, KIND_ERROR, null, null, e.message ?: e.toString())
                    }
                }.start()
            }
            REQUEST_SAVE -> {
                val id = saveId
                val uri = data?.data
                if (resultCode != Activity.RESULT_OK || uri == null) {
                    nativeReply(id, KIND_CANCELLED, null, null, null)
                    return
                }
                saveTargets[id] = uri
                nativeReply(id, KIND_SAVE_TARGET, arrayOf(displayName(uri)), null, null)
            }
        }
    }

    private fun displayName(uri: Uri): String {
        try {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    val name = c.getString(0)
                    if (!name.isNullOrBlank()) return name
                }
            }
        } catch (_: Exception) {
        }
        return uri.lastPathSegment ?: "archivo"
    }

    private fun uniqueFile(dir: File, name: String): File {
        val safe = name.replace(Regex("[\\\\/:*?\"<>|\\u0000]"), "_").trimStart('.').ifBlank { "archivo" }
        var file = File(dir, safe)
        var n = 1
        while (file.exists()) {
            val dot = safe.lastIndexOf('.')
            file = if (dot > 0) File(dir, "${safe.substring(0, dot)}-$n${safe.substring(dot)}") else File(dir, "$safe-$n")
            n++
        }
        return file
    }

    // Implemented in Rust (platform/android.rs).
    private external fun nativeReply(id: Int, kind: Int, names: Array<String>?, paths: Array<String>?, message: String?)
    private external fun nativeBack()

    companion object {
        const val REQUEST_PICK = 7001
        const val REQUEST_SAVE = 7002
        const val KIND_FILES = 0
        const val KIND_CANCELLED = 1
        const val KIND_ERROR = 2
        const val KIND_SAVE_TARGET = 3
    }
}
