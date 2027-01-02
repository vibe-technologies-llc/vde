package org.vde.phone.model

sealed interface ShareUriDecision {
    data object Allowed : ShareUriDecision

    data object NonContentScheme : ShareUriDecision

    data object MissingAuthority : ShareUriDecision

    data object OwnAuthority : ShareUriDecision
}

enum class ShareBatchError {
    EMPTY,
    TOO_MANY_FILES,
    TOO_LARGE,
    NOTHING_ALLOWED,
}

object ShareIntakePolicy {
    const val MAX_SHARED_FILES: Int = 100
    const val MAX_SHARED_TOTAL_BYTES: Long = 4L * 1024L * 1024L * 1024L
    const val MAX_SHARED_TEXT_CHARS: Int = 262_144

    fun validateUri(
        scheme: String?,
        authority: String?,
        ownPackageName: String,
    ): ShareUriDecision {
        if (!scheme.equals("content", ignoreCase = true)) {
            return ShareUriDecision.NonContentScheme
        }

        val cleanAuthority = authority?.trim()

        if (cleanAuthority.isNullOrEmpty()) {
            return ShareUriDecision.MissingAuthority
        }

        val withoutUserInfo = cleanAuthority.substringAfterLast('@')

        if (withoutUserInfo.equals(ownPackageName, ignoreCase = true) ||
            withoutUserInfo.startsWith("$ownPackageName.", ignoreCase = true)
        ) {
            return ShareUriDecision.OwnAuthority
        }

        return ShareUriDecision.Allowed
    }

    fun isPathInsideDirectory(candidateCanonicalPath: String, directoryCanonicalPath: String): Boolean {
        val dir = directoryCanonicalPath.trimEnd('/')

        if (dir.isEmpty()) {
            return false
        }

        return candidateCanonicalPath == dir || candidateCanonicalPath.startsWith("$dir/")
    }

    fun checkFileCount(count: Int): ShareBatchError? =
        when {
            count <= 0 -> ShareBatchError.EMPTY
            count > MAX_SHARED_FILES -> ShareBatchError.TOO_MANY_FILES
            else -> null
        }

    fun checkTextLength(text: String): String? {
        val trimmed = text.trim()

        if (trimmed.isEmpty() || trimmed.length > MAX_SHARED_TEXT_CHARS) {
            return null
        }

        return trimmed
    }
}
