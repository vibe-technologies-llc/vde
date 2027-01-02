package org.vde.phone.data

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import java.io.File
import org.vde.phone.model.IncomingNames
import vde.bridge.ArrivingFile
import vde.bridge.FileTaker
import vde.bridge.Hand
import vde.bridge.HookException

data class CompletedArrival(
    val displayName: String,
    val uri: Uri,
    val mimeType: String,
    val sizeBytes: Long,
)

class MediaStoreFileTaker(
    private val context: Context,
    private val onCompletedFile: (CompletedArrival) -> Unit,
) : FileTaker {
    private val lock = Any()
    private val pendingByIndex = mutableMapOf<UInt, PendingEntry>()

    private data class PendingEntry(
        val uri: Uri,
        val displayName: String,
        val mimeType: String,
        val sizeBytes: Long,
    )

    override fun begins(file: ArrivingFile, hand: Hand) {
        if (file.isFolder) {
            return
        }

        val segments = IncomingNames.safeRelativeSegments(file.path)
        val rawName = segments.last()
        val relativeSubdir =
            if (segments.size > 1) {
                segments.dropLast(1).joinToString(File.separator)
            } else {
                ""
            }
        val relativePath =
            if (relativeSubdir.isEmpty()) {
                Environment.DIRECTORY_DOWNLOADS
            } else {
                "${Environment.DIRECTORY_DOWNLOADS}${File.separator}VDE${File.separator}$relativeSubdir"
            }

        val existing = queryExistingNames(relativePath)
        val uniqueDisplayName = IncomingNames.uniqueName(rawName, existing)
        val mimeType = guessMimeType(uniqueDisplayName)
        val values =
            ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, uniqueDisplayName)
                put(MediaStore.Downloads.MIME_TYPE, mimeType)
                put(MediaStore.Downloads.RELATIVE_PATH, relativePath)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }

        val resolver = context.contentResolver
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            ?: throw HookException.Failed()

        try {
            val pfd = resolver.openFileDescriptor(uri, "rw") ?: throw HookException.Failed()

            pfd.use { descriptor ->
                hand.put(descriptor.fd)
            }

            synchronized(lock) {
                pendingByIndex[file.index] =
                    PendingEntry(
                        uri = uri,
                        displayName = uniqueDisplayName,
                        mimeType = mimeType,
                        sizeBytes = file.size.toLong(),
                    )
            }
        } catch (_: Exception) {
            runCatching { resolver.delete(uri, null, null) }
            throw HookException.Failed()
        }
    }

    override fun isWhole(file: ArrivingFile) {
        if (file.isFolder) {
            return
        }

        val entry = synchronized(lock) { pendingByIndex.remove(file.index) } ?: return
        val values =
            ContentValues().apply {
                put(MediaStore.Downloads.IS_PENDING, 0)
            }

        try {
            context.contentResolver.update(entry.uri, values, null, null)
            onCompletedFile(
                CompletedArrival(
                    displayName = entry.displayName,
                    uri = entry.uri,
                    mimeType = entry.mimeType,
                    sizeBytes = entry.sizeBytes,
                ),
            )
        } catch (_: Exception) {
            throw HookException.Failed()
        }
    }

    override fun abandoned() {
        val entries =
            synchronized(lock) {
                val copy = pendingByIndex.values.toList()

                pendingByIndex.clear()
                copy
            }

        for (entry in entries) {
            runCatching { context.contentResolver.delete(entry.uri, null, null) }
        }
    }

    private fun queryExistingNames(relativePath: String): Set<String> {
        val names = mutableSetOf<String>()
        val normalized = if (relativePath.endsWith("/")) relativePath else "$relativePath/"

        runCatching {
            context.contentResolver.query(
                MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                arrayOf(MediaStore.Downloads.DISPLAY_NAME),
                "${MediaStore.Downloads.RELATIVE_PATH} = ? OR ${MediaStore.Downloads.RELATIVE_PATH} = ?",
                arrayOf(relativePath, normalized),
                null,
            )?.use { cursor ->
                val idx = cursor.getColumnIndex(MediaStore.Downloads.DISPLAY_NAME)

                while (idx >= 0 && cursor.moveToNext()) {
                    cursor.getString(idx)?.let { names.add(it) }
                }
            }
        }

        return names
    }

    private fun guessMimeType(name: String): String {
        val ext = name.substringAfterLast('.', "").lowercase()

        if (ext.isEmpty()) {
            return "application/octet-stream"
        }

        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
    }
}
