package org.vde.phone.model

import java.net.InetAddress

data class PairingCodePreview(
    val computerName: String?,
    val port: Int,
    val addresses: List<String>,
)

data class PendingExternalPair(
    val rawCode: String,
    val preview: PairingCodePreview,
    val receivedAtElapsedMs: Long,
)

object PairingCodeParser {
    private const val SCHEME = "vde-phone:"
    private const val MAX_LENGTH = 512
    private const val MAX_NAME_LETTERS = 64
    private const val ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
    private val UNSEEN_KINDS =
        setOf(
            Character.CONTROL,
            Character.FORMAT,
            Character.LINE_SEPARATOR,
            Character.PARAGRAPH_SEPARATOR,
            Character.PRIVATE_USE,
            Character.SURROGATE,
            Character.UNASSIGNED,
        )

    fun parse(raw: String): PairingCodePreview? {
        val trimmed = raw.trim()

        if (trimmed.length > MAX_LENGTH || !trimmed.startsWith(SCHEME, ignoreCase = true)) {
            return null
        }

        val letters = trimmed.substring(SCHEME.length)

        if (letters.isEmpty()) {
            return null
        }

        val bytes = decodeBase32(letters) ?: return null
        var offset = 0
        var hasComputer = false
        var hasSecret = false
        var port: Int? = null
        val rawAddresses = mutableListOf<ByteArray>()
        var name: String? = null

        while (offset < bytes.size) {
            val keyRes = readVarint(bytes, offset) ?: return null
            val key = keyRes.first

            offset = keyRes.second

            val field = (key ushr 1).toInt()
            val isBytes = (key and 1L) != 0L

            if (!isBytes) {
                val numRes = readVarint(bytes, offset) ?: return null

                offset = numRes.second

                if (field == 3) {
                    val v = numRes.first

                    if (v !in 1L..65535L) {
                        return null
                    }

                    port = v.toInt()
                }
            } else {
                val lenRes = readVarint(bytes, offset) ?: return null
                val len = lenRes.first.toInt()

                offset = lenRes.second

                if (len < 0 || offset + len > bytes.size) {
                    return null
                }

                val slice = bytes.copyOfRange(offset, offset + len)

                offset += len

                when (field) {
                    1 -> {
                        if (slice.size != 32) return null
                        hasComputer = true
                    }
                    2 -> {
                        if (slice.size != 16) return null
                        hasSecret = true
                    }
                    4 -> {
                        if (slice.size != 4 && slice.size != 16) return null
                        rawAddresses.add(slice)
                    }
                    5 -> {
                        name = nameFromAStranger(slice)
                    }
                }
            }
        }

        if (!hasComputer || !hasSecret || port == null) {
            return null
        }

        val formatted =
            rawAddresses.mapNotNull { octets ->
                runCatching {
                    val host = InetAddress.getByAddress(octets).hostAddress ?: return@runCatching null

                    if (octets.size == 16) "[$host]:$port" else "$host:$port"
                }.getOrNull()
            }

        return PairingCodePreview(
            computerName = name,
            port = port,
            addresses = formatted,
        )
    }

    private fun nameFromAStranger(bytes: ByteArray): String? {
        val visible = StringBuilder()

        String(bytes, Charsets.UTF_8)
            .codePoints()
            .filter { Character.getType(it).toByte() !in UNSEEN_KINDS }
            .limit(MAX_NAME_LETTERS.toLong())
            .forEach { visible.appendCodePoint(it) }

        return visible.trim().toString().takeIf { it.isNotEmpty() }
    }

    private fun decodeBase32(letters: String): ByteArray? {
        val out = ByteArray((letters.length * 5) / 8)
        var outIndex = 0
        var bits = 0
        var held = 0

        for (ch in letters) {
            val idx = ALPHABET.indexOf(ch.uppercaseChar())

            if (idx < 0) {
                return null
            }

            bits = (bits shl 5) or idx
            held += 5

            if (held >= 8) {
                held -= 8
                if (outIndex < out.size) {
                    out[outIndex] = ((bits ushr held) and 0xFF).toByte()
                    outIndex += 1
                }
            }

            bits = bits and 0xFF
        }

        return out.copyOf(outIndex)
    }

    private fun readVarint(bytes: ByteArray, start: Int): Pair<Long, Int>? {
        var result = 0L
        var offset = start

        for (place in 0 until 10) {
            if (offset >= bytes.size) {
                return null
            }

            val b = bytes[offset].toInt() and 0xFF

            offset += 1

            val part = (b and 0x7F).toLong()

            result = result or (part shl (7 * place))

            if ((b and 0x80) == 0) {
                return result to offset
            }
        }

        return null
    }
}

object ExternalPairGate {
    const val TAP_GUARD_MS: Long = 500L

    fun offer(
        current: PendingExternalPair?,
        rawCode: String,
        nowElapsedMs: Long,
    ): PendingExternalPair? {
        if (current != null) {
            return current
        }

        val preview = PairingCodeParser.parse(rawCode) ?: return null

        return PendingExternalPair(
            rawCode = rawCode.trim(),
            preview = preview,
            receivedAtElapsedMs = nowElapsedMs,
        )
    }

    fun isPairEnabled(pending: PendingExternalPair, nowElapsedMs: Long): Boolean =
        nowElapsedMs - pending.receivedAtElapsedMs >= TAP_GUARD_MS

    fun accept(pending: PendingExternalPair?, nowElapsedMs: Long): String? {
        if (pending == null || !isPairEnabled(pending, nowElapsedMs)) {
            return null
        }

        return pending.rawCode
    }

    fun isTouchObscured(flags: Int, flagObscured: Int, flagPartiallyObscured: Int): Boolean =
        (flags and (flagObscured or flagPartiallyObscured)) != 0
}
