package org.vde.phone.data

import java.io.File
import java.io.FileOutputStream
import java.io.IOException

class AtomicSealedFile(
    private val target: File,
    private val renamer: (File, File) -> Boolean = { src, dst -> src.renameTo(dst) },
) {
    private val tempFile = File(target.parentFile, "${target.name}.tmp")
    private val asideFile = File(target.parentFile, "${target.name}.unreadable")

    fun readBytesOrNull(): ByteArray? {
        if (!target.exists()) {
            return null
        }

        return target.readBytes()
    }

    fun writeBytesAtomically(payload: ByteArray) {
        val parent = target.parentFile

        if (parent != null && !parent.exists()) {
            parent.mkdirs()
        }

        try {
            FileOutputStream(tempFile).use { stream ->
                stream.write(payload)
                stream.flush()
                stream.fd.sync()
            }

            if (!renamer(tempFile, target)) {
                tempFile.delete()
                throw IOException("atomic rename failed")
            }
        } catch (e: IOException) {
            tempFile.delete()
            throw e
        } catch (e: Exception) {
            tempFile.delete()
            throw IOException("atomic write failed", e)
        }
    }

    fun existsNonEmpty(): Boolean = target.exists() && target.length() > 0L

    fun setAside() {
        if (target.exists() && !renamer(target, asideFile)) {
            target.delete()
        }

        tempFile.delete()
    }

    fun delete() {
        target.delete()
        tempFile.delete()
        asideFile.delete()
    }
}
