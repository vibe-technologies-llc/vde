package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyboardDiffTest {
    private fun backspaces(count: Int): List<SteeringOutput> =
        buildList {
            repeat(count) {
                add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, true))
                add(SteeringOutput.Key(SteeringCodes.KEY_BACKSPACE, false))
            }
        }

    @Test
    fun replacedWordsSendExactBackspacesByCodePointAndReplacementText() {
        val synced = mutableListOf<Pair<String, Boolean>>()
        val host = SyncedKeyboardHost(onSyncEditor = { text, reset -> synced.add(text to reset) })

        assertEquals(listOf(SteeringOutput.Typed("teh")), host.onEditorTextChanged("teh"))
        assertEquals(
            backspaces(2) + listOf(SteeringOutput.Typed("he ")),
            host.onEditorTextChanged("the "),
        )
        assertEquals(
            listOf(SteeringOutput.Typed("recieve")),
            host.onEditorTextChanged("the recieve"),
        )
        assertEquals(
            backspaces(4) + listOf(SteeringOutput.Typed("eive")),
            host.onEditorTextChanged("the receive"),
        )

        val fullReplace = SyncedKeyboardHost(onSyncEditor = { _, _ -> })

        fullReplace.onEditorTextChanged("foo")
        assertEquals(
            backspaces(3) + listOf(SteeringOutput.Typed("bar")),
            fullReplace.onEditorTextChanged("bar"),
        )
    }

    @Test
    fun typingOver128CharactersTrimsEditorAndSessionTogetherWithoutSpuriousBackspaces() {
        var editor = ""
        var restarts = 0
        val host =
            SyncedKeyboardHost(
                onSyncEditor = { text, reset ->
                    editor = text
                    if (reset) {
                        restarts++
                    }
                },
            )
        val emitted = mutableListOf<SteeringOutput>()

        for (i in 0 until 200) {
            val ch = ('a'.code + (i % 26)).toChar()

            editor += ch
            emitted.addAll(host.onEditorTextChanged(editor))
            assertTrue(editor.codePointCount(0, editor.length) <= KeyboardSession.MAX_CONTEXT_CODE_POINTS)
        }

        assertTrue(restarts > 0)
        assertTrue(emitted.none { it is SteeringOutput.Key && it.code == SteeringCodes.KEY_BACKSPACE })
        assertEquals(200, emitted.filterIsInstance<SteeringOutput.Typed>().sumOf { it.text.length })

        val beforeReplace = editor
        val replaced = beforeReplace.dropLast(3) + "xyz"
        val correction = host.onEditorTextChanged(replaced)

        assertEquals(
            backspaces(3) + listOf(SteeringOutput.Typed("xyz")),
            correction,
        )
    }

    @Test
    fun shortcutClearsEditorAndSessionTogetherSoNextLetterDoesNotRetypeOldText() {
        var editor = ""
        var restarts = 0
        val host =
            SyncedKeyboardHost(
                onSyncEditor = { text, reset ->
                    editor = text
                    if (reset) {
                        restarts++
                    }
                },
            )

        editor += "hello"
        assertEquals(listOf(SteeringOutput.Typed("hello")), host.onEditorTextChanged(editor))

        assertEquals(
            listOf(SteeringOutput.Key(SteeringCodes.KEY_LEFTCTRL, true)),
            host.toggleModifier(ModifierKey.CTRL),
        )
        assertTrue(host.hasHeldModifiers())

        editor += "c"
        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_C, true),
                SteeringOutput.Key(SteeringCodes.KEY_C, false),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTCTRL, false),
            ),
            host.onEditorTextChanged(editor),
        )
        assertFalse(host.hasHeldModifiers())
        assertEquals("", editor)
        assertEquals("", host.editorText())
        assertTrue(restarts >= 1)

        editor += "x"
        assertEquals(listOf(SteeringOutput.Typed("x")), host.onEditorTextChanged(editor))
    }

    @Test
    fun pointerClickClearsEditorAndSessionSoSubsequentTypingNeverDeletesPriorText() {
        var editor = ""
        var restarts = 0
        val host =
            SyncedKeyboardHost(
                onSyncEditor = { text, reset ->
                    editor = text
                    if (reset) {
                        restarts++
                    }
                },
            )

        editor += "hello"
        host.onEditorTextChanged(editor)

        val beforeRestarts = restarts

        assertTrue(host.onCaretMoved().isEmpty())
        assertEquals("", editor)
        assertEquals("", host.editorText())
        assertEquals(beforeRestarts + 1, restarts)

        editor += "world"
        assertEquals(listOf(SteeringOutput.Typed("world")), host.onEditorTextChanged(editor))
    }

    @Test
    fun emojiReplacementCountsOneCodePointNotTwoUtf16Units() {
        val host = SyncedKeyboardHost(onSyncEditor = { _, _ -> })

        assertEquals(listOf(SteeringOutput.Typed("hi 🎉")), host.onEditorTextChanged("hi 🎉"))
        assertEquals(
            backspaces(1) + listOf(SteeringOutput.Typed("😊")),
            host.onEditorTextChanged("hi 😊"),
        )
    }

    @Test
    fun backspaceOnEmptyBufferStillSendsBackspaceKey() {
        val host = SyncedKeyboardHost(onSyncEditor = { _, _ -> })

        assertEquals(backspaces(1), host.onBackspaceKey())
    }

    @Test
    fun specialKeysAndClearSessionReleaseAllModifiersAndClearEditor() {
        var editor = ""
        val host = SyncedKeyboardHost(onSyncEditor = { text, _ -> editor = text })

        editor = "abc"
        host.onEditorTextChanged(editor)
        host.toggleModifier(ModifierKey.SUPER)
        host.toggleModifier(ModifierKey.SHIFT)
        assertTrue(host.hasHeldModifiers())

        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_LEFTSHIFT, false),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, false),
            ),
            host.clearSession(),
        )
        assertFalse(host.hasHeldModifiers())
        assertEquals("", editor)
        assertEquals("", host.editorText())
    }

    @Test
    fun longTextChunksWithinWireLimitWithoutSplittingCodePoints() {
        val text = "ä🎉".repeat(80)
        val chunks = KeyboardDiff.chunkUtf8(text, maxBytes = 256)

        assertTrue(chunks.size >= 2)
        assertEquals(text, chunks.joinToString(""))
        assertTrue(chunks.all { it.toByteArray(Charsets.UTF_8).size <= 256 })
    }
}
