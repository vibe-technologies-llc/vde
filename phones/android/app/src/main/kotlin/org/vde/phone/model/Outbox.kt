package org.vde.phone.model

import kotlinx.serialization.Serializable

@Serializable
data class QueuedFile(
    val displayName: String,
    val stagedPath: String,
    val mimeType: String? = null,
    val sizeBytes: Long,
    val modifiedMs: Long? = null,
)

@Serializable
sealed interface QueuedKind {
    @Serializable
    data class Link(val address: String) : QueuedKind

    @Serializable
    data class Clipboard(val text: String) : QueuedKind

    @Serializable
    data class Files(
        val files: List<QueuedFile>,
        val transferId: String? = null,
        val lastPercent: Int = 0,
        val paused: Boolean = false,
    ) : QueuedKind
}

@Serializable
data class QueuedItem(
    val id: String,
    val computerId: String,
    val createdAtMs: Long,
    val kind: QueuedKind,
) {
    val totalBytes: Long
        get() =
            when (val k = kind) {
                is QueuedKind.Files -> k.files.sumOf { it.sizeBytes }
                else -> 0L
            }
}

data class OutboxPartition(
    val active: List<QueuedItem>,
    val expired: List<QueuedItem>,
)

object OutboxPolicy {
    const val RETENTION_MS: Long = 7L * 24L * 60L * 60L * 1000L

    fun isExpired(item: QueuedItem, nowMs: Long): Boolean = nowMs - item.createdAtMs >= RETENTION_MS

    fun partitionExpired(items: List<QueuedItem>, nowMs: Long): OutboxPartition {
        val active = mutableListOf<QueuedItem>()
        val expired = mutableListOf<QueuedItem>()

        for (item in items) {
            if (isExpired(item, nowMs)) {
                expired.add(item)
            } else {
                active.add(item)
            }
        }

        return OutboxPartition(active = active, expired = expired)
    }

    fun enqueue(items: List<QueuedItem>, newItem: QueuedItem): List<QueuedItem> {
        if (newItem.kind is QueuedKind.Clipboard) {
            val withoutOldClipboard =
                items.filterNot { it.computerId == newItem.computerId && it.kind is QueuedKind.Clipboard }

            return withoutOldClipboard + newItem
        }

        return items + newItem
    }

    fun remove(items: List<QueuedItem>, itemId: String): List<QueuedItem> =
        items.filterNot { it.id == itemId }

    fun removeForComputer(items: List<QueuedItem>, computerId: String): List<QueuedItem> =
        items.filterNot { it.computerId == computerId }

    fun attachTransferId(
        items: List<QueuedItem>,
        itemId: String,
        transferId: String,
    ): List<QueuedItem> =
        items.map { item ->
            val kind = item.kind

            if (item.id == itemId && kind is QueuedKind.Files) {
                item.copy(kind = kind.copy(transferId = transferId, paused = false))
            } else {
                item
            }
        }

    fun markPaused(
        items: List<QueuedItem>,
        transferId: String,
        percent: Int,
    ): List<QueuedItem> =
        items.map { item ->
            val kind = item.kind

            if (kind is QueuedKind.Files && kind.transferId == transferId) {
                item.copy(kind = kind.copy(paused = true, lastPercent = percent.coerceIn(0, 99)))
            } else {
                item
            }
        }

    fun markResumed(
        items: List<QueuedItem>,
        itemId: String,
    ): List<QueuedItem> =
        items.map { item ->
            val kind = item.kind

            if (item.id == itemId && kind is QueuedKind.Files) {
                item.copy(kind = kind.copy(paused = false))
            } else {
                item
            }
        }

    fun recordTransferProgress(
        items: List<QueuedItem>,
        transferId: String,
        percent: Int,
    ): List<QueuedItem> =
        items.map { item ->
            val kind = item.kind

            if (kind is QueuedKind.Files && kind.transferId == transferId) {
                item.copy(kind = kind.copy(lastPercent = percent.coerceIn(0, 100)))
            } else {
                item
            }
        }

    fun findByTransferId(items: List<QueuedItem>, transferId: String): QueuedItem? =
        items.firstOrNull { item ->
            val kind = item.kind

            kind is QueuedKind.Files && kind.transferId == transferId
        }

    fun reorderFiles(
        items: List<QueuedItem>,
        computerId: String,
        fromIndex: Int,
        toIndex: Int,
    ): List<QueuedItem> {
        val matchingIndices =
            items.indices.filter { index ->
                items[index].computerId == computerId && items[index].kind is QueuedKind.Files
            }

        if (fromIndex !in matchingIndices.indices || toIndex !in matchingIndices.indices || fromIndex == toIndex) {
            return items
        }

        val reorderedFiles = matchingIndices.map { items[it] }.toMutableList()
        val moved = reorderedFiles.removeAt(fromIndex)

        reorderedFiles.add(toIndex, moved)

        val mutable = items.toMutableList()
        for (i in matchingIndices.indices) {
            mutable[matchingIndices[i]] = reorderedFiles[i]
        }

        return mutable
    }

    fun dueForComputer(items: List<QueuedItem>, computerId: String, nowMs: Long): List<QueuedItem> =
        items.filter { item ->
            item.computerId == computerId &&
                !isExpired(item, nowMs) &&
                (item.kind !is QueuedKind.Files || !item.kind.paused)
        }
}
