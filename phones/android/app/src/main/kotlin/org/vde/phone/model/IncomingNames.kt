package org.vde.phone.model

object IncomingNames {
    private const val FALLBACK_NAME = "file"
    private const val MAX_UTF8_BYTES = 120
    private val FORBIDDEN_CHARS = setOf('/', '\\', ':', '*', '?', '"', '<', '>', '|')

    fun sanitizeSegment(raw: String): String {
        val cleaned =
            buildString(raw.length) {
                for (ch in raw) {
                    if (ch.code < 0x20 || ch.code == 0x7F || ch in FORBIDDEN_CHARS) {
                        append('_')
                    } else {
                        append(ch)
                    }
                }
            }
                .trim()
                .trimStart('.')
                .trimEnd('.')
                .trim()

        if (cleaned.isEmpty() || cleaned == "." || cleaned == "..") {
            return FALLBACK_NAME
        }

        val collapsed = cleaned.replace("..", "_")
        val bounded = truncateUtf8PreservingExtension(collapsed, MAX_UTF8_BYTES)

        return if (bounded.isEmpty() || bounded == "." || bounded == "..") {
            FALLBACK_NAME
        } else {
            bounded
        }
    }

    fun safeRelativeSegments(path: List<String>): List<String> {
        val result = path.map { sanitizeSegment(it) }.filter { it.isNotEmpty() }

        return result.ifEmpty { listOf(FALLBACK_NAME) }
    }

    fun safeFileName(path: List<String>): String = safeRelativeSegments(path).last()

    fun uniqueName(desired: String, existing: Set<String>): String {
        val base = sanitizeSegment(desired)

        if (base !in existing) {
            return base
        }

        val dot = base.lastIndexOf('.')
        val hasExtension = dot > 0 && dot < base.length - 1
        val stem = if (hasExtension) base.substring(0, dot) else base
        val ext = if (hasExtension) base.substring(dot) else ""

        var index = 1
        while (true) {
            val candidate = "$stem ($index)$ext"

            if (candidate !in existing) {
                return candidate
            }

            index += 1
        }
    }

    private fun truncateUtf8PreservingExtension(name: String, maxBytes: Int): String {
        if (name.toByteArray(Charsets.UTF_8).size <= maxBytes) {
            return name
        }

        val dot = name.lastIndexOf('.')
        val hasExtension = dot > 0 && dot < name.length - 1
        val ext = if (hasExtension) name.substring(dot) else ""
        val extBytes = ext.toByteArray(Charsets.UTF_8).size
        val usableExt = if (extBytes < maxBytes / 2) ext else ""
        val budget = maxBytes - usableExt.toByteArray(Charsets.UTF_8).size
        val stem = if (usableExt.isNotEmpty()) name.substring(0, dot) else name

        val out = StringBuilder()
        var used = 0
        for (ch in stem) {
            val size = ch.toString().toByteArray(Charsets.UTF_8).size

            if (used + size > budget) {
                break
            }

            out.append(ch)
            used += size
        }

        return out.toString().trimEnd('.', ' ') + usableExt
    }
}
