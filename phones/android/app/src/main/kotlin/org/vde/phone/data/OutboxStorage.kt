package org.vde.phone.data

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.system.Os
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.UUID
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.vde.phone.model.IncomingNames
import org.vde.phone.model.QueuedFile
import org.vde.phone.model.QueuedItem
import org.vde.phone.model.QueuedKind
import org.vde.phone.model.ShareIntakePolicy
import org.vde.phone.model.ShareUriDecision

sealed interface StageSharedResult {
    data class Staged(val file: QueuedFile) : StageSharedResult

    data object Rejected : StageSharedResult

    data object TooLarge : StageSharedResult
}

class OutboxStorage(private val context: Context) {
    private val outboxFile = AtomicSealedFile(File(context.filesDir, "outbox.json"))
    private val stagedDir = File(context.filesDir, "staged").apply { mkdirs() }
    private val lock = Any()
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    fun load(): List<QueuedItem> =
        synchronized(lock) {
            val raw = runCatching { outboxFile.readBytesOrNull() }.getOrNull() ?: return emptyList()

            runCatching { json.decodeFromString<List<QueuedItem>>(String(raw, Charsets.UTF_8)) }
                .getOrDefault(emptyList())
        }

    fun save(items: List<QueuedItem>) {
        synchronized(lock) {
            val encoded = json.encodeToString(items).toByteArray(Charsets.UTF_8)

            runCatching { outboxFile.writeBytesAtomically(encoded) }.getOrNull()
        }
    }

    fun stageUri(uri: Uri): QueuedFile? {
        val result = stageSharedUri(uri, ShareIntakePolicy.MAX_SHARED_TOTAL_BYTES)

        return (result as? StageSharedResult.Staged)?.file
    }

    fun stageSharedUri(uri: Uri, remainingByteBudget: Long): StageSharedResult {
        if (ShareIntakePolicy.validateUri(uri.scheme, uri.authority, context.packageName) !=
            ShareUriDecision.Allowed
        ) {
            return StageSharedResult.Rejected
        }

        val resolver = context.contentResolver
        val meta = queryMeta(uri)
        val safeName = IncomingNames.sanitizeSegment(meta.first)
        val target = File(stagedDir, "${UUID.randomUUID()}_$safeName")

        return try {
            val pfd = resolver.openFileDescriptor(uri, "r") ?: return StageSharedResult.Rejected

            pfd.use { descriptor ->
                if (pointsIntoOwnDataDir(descriptor.fd)) {
                    return StageSharedResult.Rejected
                }

                var totalWritten = 0L

                FileInputStream(descriptor.fileDescriptor).use { input ->
                    FileOutputStream(target).use { output ->
                        val buffer = ByteArray(64 * 1024)

                        while (true) {
                            val read = input.read(buffer)

                            if (read <= 0) {
                                break
                            }

                            totalWritten += read
                            if (totalWritten > remainingByteBudget) {
                                target.delete()
                                return StageSharedResult.TooLarge
                            }

                            output.write(buffer, 0, read)
                        }
                    }
                }
            }

            StageSharedResult.Staged(
                QueuedFile(
                    displayName = safeName,
                    stagedPath = target.absolutePath,
                    mimeType = resolver.getType(uri),
                    sizeBytes = target.length(),
                    modifiedMs = System.currentTimeMillis(),
                ),
            )
        } catch (_: Exception) {
            target.delete()
            StageSharedResult.Rejected
        }
    }

    fun stageExistingFile(file: File, displayName: String? = null, mimeType: String? = null): QueuedFile? {
        if (!file.exists() || !file.isFile) {
            return null
        }

        val safeName = IncomingNames.sanitizeSegment(displayName ?: file.name)

        return QueuedFile(
            displayName = safeName,
            stagedPath = file.absolutePath,
            mimeType = mimeType,
            sizeBytes = file.length(),
            modifiedMs = file.lastModified().takeIf { it > 0L },
        )
    }

    fun deleteStagedFiles(item: QueuedItem) {
        val kind = item.kind

        if (kind !is QueuedKind.Files) {
            return
        }

        val stagedCanonical = stagedDir.canonicalFile
        for (file in kind.files) {
            val candidate = File(file.stagedPath)

            try {
                if (candidate.canonicalFile.parentFile == stagedCanonical) {
                    candidate.delete()
                }
            } catch (_: Exception) {
            }
        }
    }

    fun clearAll() {
        synchronized(lock) {
            outboxFile.delete()
            stagedDir.listFiles()?.forEach { it.delete() }
        }
    }

    private fun pointsIntoOwnDataDir(fd: Int): Boolean {
        val dataDir =
            runCatching { File(context.applicationInfo.dataDir).canonicalPath }.getOrNull()
                ?: return true
        val resolved =
            runCatching { Os.readlink("/proc/self/fd/$fd") }.getOrNull() ?: return false
        val canonical = runCatching { File(resolved).canonicalPath }.getOrDefault(resolved)

        return ShareIntakePolicy.isPathInsideDirectory(canonical, dataDir)
    }

    private fun queryMeta(uri: Uri): Pair<String, Long> {
        var name = uri.lastPathSegment?.substringAfterLast('/') ?: "file"
        var size = 0L

        try {
            context.contentResolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
                null,
                null,
                null,
            )?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)

                    if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                        name = cursor.getString(nameIdx)
                    }

                    if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) {
                        size = cursor.getLong(sizeIdx)
                    }
                }
            }
        } catch (_: Exception) {
        }

        return name to size
    }
}
