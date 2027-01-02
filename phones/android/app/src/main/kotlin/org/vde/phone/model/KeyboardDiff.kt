package org.vde.phone.model

enum class ModifierKey(val evdevCode: Int) {
    CTRL(SteeringCodes.KEY_LEFTCTRL),
    ALT(SteeringCodes.KEY_LEFTALT),
    SUPER(SteeringCodes.KEY_LEFTMETA),
    SHIFT(SteeringCodes.KEY_LEFTSHIFT),
}

data class KeyboardUpdate(
    val outputs: List<SteeringOutput>,
    val syncedText: String,
    val resetInput: Boolean,
)

object KeyboardDiff {
    private const val MAX_TYPED_BYTES = 256

    data class EditStep(
        val backspaces: Int,
        val inserted: String,
    )

    fun diff(previous: String, current: String): EditStep {
        val prevPoints = codePointsOf(previous)
        val currPoints = codePointsOf(current)
        var common = 0

        while (common < prevPoints.size &&
            common < currPoints.size &&
            prevPoints[common] == currPoints[common]
        ) {
            common++
        }

        val backspaces = prevPoints.size - common
        val inserted = buildString {
            for (i in common until currPoints.size) {
                appendCodePoint(currPoints[i])
            }
        }

        return EditStep(backspaces = backspaces, inserted = inserted)
    }

    fun toSteeringOutputs(step: EditStep): List<SteeringOutput> {
        val out = mutableListOf<SteeringOutput>()

        repeat(step.backspaces) {
            out.add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, true))
            out.add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, false))
        }

        if (step.inserted.isNotEmpty()) {
            for (chunk in chunkUtf8(step.inserted, MAX_TYPED_BYTES)) {
                out.add(SteeringOutput.Typed(chunk))
            }
        }

        return out
    }

    fun chunkUtf8(text: String, maxBytes: Int = MAX_TYPED_BYTES): List<String> {
        if (text.isEmpty()) {
            return emptyList()
        }

        val chunks = mutableListOf<String>()
        val current = StringBuilder()
        var currentBytes = 0
        var i = 0

        while (i < text.length) {
            val cp = text.codePointAt(i)
            val charCount = Character.charCount(cp)
            val cpBytes = utf8Length(cp)

            if (currentBytes + cpBytes > maxBytes && current.isNotEmpty()) {
                chunks.add(current.toString())
                current.setLength(0)
                currentBytes = 0
            }

            current.appendCodePoint(cp)
            currentBytes += cpBytes
            i += charCount
        }

        if (current.isNotEmpty()) {
            chunks.add(current.toString())
        }

        return chunks
    }

    private fun codePointsOf(text: String): IntArray {
        val count = text.codePointCount(0, text.length)
        val result = IntArray(count)
        var offset = 0

        for (i in 0 until count) {
            val cp = text.codePointAt(offset)

            result[i] = cp
            offset += Character.charCount(cp)
        }

        return result
    }

    private fun utf8Length(codePoint: Int): Int =
        when {
            codePoint <= 0x7F -> 1
            codePoint <= 0x7FF -> 2
            codePoint <= 0xFFFF -> 3
            else -> 4
        }
}

class KeyboardSession {
    private var buffer: String = ""
    private val heldModifiers = LinkedHashSet<ModifierKey>()

    fun currentBuffer(): String = buffer

    fun activeModifiers(): Set<ModifierKey> = heldModifiers.toSet()

    fun hasHeldModifiers(): Boolean = heldModifiers.isNotEmpty()

    fun toggleModifier(modifier: ModifierKey): List<SteeringOutput> =
        if (heldModifiers.remove(modifier)) {
            listOf(SteeringOutput.Key(modifier.evdevCode, false))
        } else {
            heldModifiers.add(modifier)
            listOf(SteeringOutput.Key(modifier.evdevCode, true))
        }

    fun onTextChanged(newText: String): KeyboardUpdate {
        val hasCommandModifier =
            heldModifiers.any {
                it == ModifierKey.CTRL || it == ModifierKey.ALT || it == ModifierKey.SUPER
            }

        if (hasCommandModifier) {
            val step = KeyboardDiff.diff(buffer, newText)
            val out = mutableListOf<SteeringOutput>()

            if (step.backspaces > 0 && step.inserted.isEmpty()) {
                repeat(step.backspaces) {
                    out.add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, true))
                    out.add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, false))
                }
            } else if (step.inserted.length == 1) {
                val key = SteeringCodes.evdevKeyForAscii(step.inserted[0])

                if (key != null) {
                    out.add(SteeringOutput.Key(key, true))
                    out.add(SteeringOutput.Key(key, false))
                } else {
                    out.addAll(KeyboardDiff.toSteeringOutputs(KeyboardDiff.EditStep(0, step.inserted)))
                }
            } else if (step.inserted.isNotEmpty()) {
                out.addAll(KeyboardDiff.toSteeringOutputs(KeyboardDiff.EditStep(0, step.inserted)))
            }

            out.addAll(releaseAllModifiers())
            buffer = ""
            return KeyboardUpdate(outputs = out, syncedText = "", resetInput = true)
        }

        val step = KeyboardDiff.diff(buffer, newText)
        val trimmed = trimToRecent(newText)

        buffer = trimmed
        return KeyboardUpdate(
            outputs = KeyboardDiff.toSteeringOutputs(step),
            syncedText = trimmed,
            resetInput = trimmed != newText,
        )
    }

    fun onSpecialKey(evdevCode: Int): KeyboardUpdate {
        val out = mutableListOf<SteeringOutput>()

        out.add(SteeringOutput.Key(evdevCode, true))
        out.add(SteeringOutput.Key(evdevCode, false))
        out.addAll(releaseAllModifiers())
        buffer = ""
        return KeyboardUpdate(outputs = out, syncedText = "", resetInput = true)
    }

    fun onBackspaceKey(): KeyboardUpdate {
        val out = mutableListOf<SteeringOutput>()
        val hadMods = heldModifiers.isNotEmpty()

        if (buffer.isNotEmpty()) {
            val lastOffset = buffer.offsetByCodePoints(buffer.length, -1)

            buffer = buffer.substring(0, lastOffset)
        }

        out.add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, true))
        out.add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, false))
        out.addAll(releaseAllModifiers())
        return KeyboardUpdate(outputs = out, syncedText = buffer, resetInput = hadMods)
    }

    fun onCaretMoved(): KeyboardUpdate {
        val neededReset = buffer.isNotEmpty()

        buffer = ""
        return KeyboardUpdate(outputs = emptyList(), syncedText = "", resetInput = neededReset)
    }

    fun releaseAllModifiers(): List<SteeringOutput> {
        if (heldModifiers.isEmpty()) {
            return emptyList()
        }

        val out = heldModifiers.toList().asReversed().map { SteeringOutput.Key(it.evdevCode, false) }

        heldModifiers.clear()
        return out
    }

    fun clearSession(): KeyboardUpdate {
        val hadContent = buffer.isNotEmpty()

        buffer = ""
        return KeyboardUpdate(
            outputs = releaseAllModifiers(),
            syncedText = "",
            resetInput = hadContent,
        )
    }

    private fun trimToRecent(text: String): String {
        val count = text.codePointCount(0, text.length)

        if (count <= MAX_CONTEXT_CODE_POINTS) {
            return text
        }

        val start = text.offsetByCodePoints(text.length, -MAX_CONTEXT_CODE_POINTS)

        return text.substring(start)
    }

    companion object {
        const val MAX_CONTEXT_CODE_POINTS = 128
    }
}

class SyncedKeyboardHost(
    private val session: KeyboardSession = KeyboardSession(),
    private val onSyncEditor: (syncedText: String, resetInput: Boolean) -> Unit,
) {
    private var editorText: String = ""

    fun editorText(): String = editorText

    fun activeModifiers(): Set<ModifierKey> = session.activeModifiers()

    fun hasHeldModifiers(): Boolean = session.hasHeldModifiers()

    fun toggleModifier(modifier: ModifierKey): List<SteeringOutput> =
        session.toggleModifier(modifier)

    fun onEditorTextChanged(newText: String): List<SteeringOutput> {
        editorText = newText
        return apply(session.onTextChanged(newText))
    }

    fun onSpecialKey(evdevCode: Int): List<SteeringOutput> = apply(session.onSpecialKey(evdevCode))

    fun onBackspaceKey(): List<SteeringOutput> = apply(session.onBackspaceKey())

    fun onCaretMoved(): List<SteeringOutput> = apply(session.onCaretMoved())

    fun clearSession(): List<SteeringOutput> = apply(session.clearSession())

    private fun apply(update: KeyboardUpdate): List<SteeringOutput> {
        val changed = editorText != update.syncedText || update.resetInput

        editorText = update.syncedText
        if (changed) {
            onSyncEditor(update.syncedText, update.resetInput)
        }

        return update.outputs
    }
}
