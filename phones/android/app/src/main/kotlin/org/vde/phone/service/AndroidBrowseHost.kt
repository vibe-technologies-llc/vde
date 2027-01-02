package org.vde.phone.service

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import org.vde.phone.model.BrowseFilesPolicy
import vde.bridge.BrowseHost
import vde.bridge.BrowseRoot

class AndroidBrowseHost(private val context: Context) : BrowseHost {
    override fun roots(): List<BrowseRoot> {
        val hasAccess = hasAllFilesAccess(context)

        if (!hasAccess) {
            return emptyList()
        }

        val candidates = mutableListOf<Pair<String, String>>()
        val primary = runCatching { Environment.getExternalStorageDirectory() }.getOrNull()

        if (primary != null && primary.isDirectory) {
            candidates.add(INTERNAL_STORAGE_LABEL to primary.absolutePath)
        }

        val storageManager = context.getSystemService(StorageManager::class.java)

        if (storageManager != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            for (volume in storageManager.storageVolumes) {
                if (!volume.isRemovable || volume.state != Environment.MEDIA_MOUNTED) {
                    continue
                }

                val dir = volume.directory ?: continue

                if (!dir.isDirectory) {
                    continue
                }

                val label =
                    volume.getDescription(context)?.trim()?.takeIf { it.isNotEmpty() }
                        ?: SD_CARD_LABEL

                candidates.add(label to dir.absolutePath)
            }
        }

        return BrowseFilesPolicy.buildRoots(true, candidates).map { spec ->
            BrowseRoot(
                name = spec.name,
                path = spec.path,
                hide = spec.hide,
            )
        }
    }

    override fun changed(path: String) {
        if (path.isBlank()) {
            return
        }

        try {
            MediaScannerConnection.scanFile(context, arrayOf(path), null, null)
        } catch (_: Throwable) {
        }
    }

    companion object {
        private const val INTERNAL_STORAGE_LABEL = "Internal storage"
        private const val SD_CARD_LABEL = "SD card"

        fun hasAllFilesAccess(context: Context): Boolean =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Environment.isExternalStorageManager()
            } else {
                context.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
                    PackageManager.PERMISSION_GRANTED
            }
    }
}
