package org.vde.phone.model

import java.net.URI

object LinkSafety {
    fun parseOpenableWebLink(raw: String): String? {
        val trimmed = raw.trim()

        if (trimmed.isEmpty() || trimmed.any { it.isWhitespace() || it.code < 0x20 || it.code == 0x7F }) {
            return null
        }

        val parsed = runCatching { URI(trimmed) }.getOrNull() ?: return null
        val scheme = parsed.scheme?.lowercase() ?: return null

        if (scheme != "http" && scheme != "https") {
            return null
        }

        val host = parsed.host?.takeIf { it.isNotBlank() } ?: parsed.rawAuthority?.takeIf { it.isNotBlank() } ?: return null

        if (host.startsWith(".") || host.contains("..")) {
            return null
        }

        return trimmed
    }

    fun looksLikeWebLink(raw: String): Boolean = parseOpenableWebLink(raw) != null

    fun displayHostAndPath(url: String): String {
        val trimmed = url.trim()
        val withoutScheme =
            when {
                trimmed.startsWith("https://", ignoreCase = true) -> trimmed.substring(8)
                trimmed.startsWith("http://", ignoreCase = true) -> trimmed.substring(7)
                else -> trimmed
            }

        return withoutScheme.trimEnd('/')
    }
}
