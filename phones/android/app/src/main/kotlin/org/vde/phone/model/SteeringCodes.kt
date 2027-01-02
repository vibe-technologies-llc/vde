package org.vde.phone.model

object SteeringCodes {
    const val FIXED_SCALE: Double = 256.0

    const val BTN_LEFT: Int = 0x110
    const val BTN_RIGHT: Int = 0x111
    const val BTN_MIDDLE: Int = 0x112

    const val KEY_ESC: Int = 1
    const val KEY_1: Int = 2
    const val KEY_2: Int = 3
    const val KEY_3: Int = 4
    const val KEY_4: Int = 5
    const val KEY_5: Int = 6
    const val KEY_6: Int = 7
    const val KEY_7: Int = 8
    const val KEY_8: Int = 9
    const val KEY_9: Int = 10
    const val KEY_0: Int = 11
    const val KEY_MINUS: Int = 12
    const val KEY_EQUAL: Int = 13
    const val KEY_BACKSPACE: Int = 14
    const val KEY_TAB: Int = 15
    const val KEY_Q: Int = 16
    const val KEY_W: Int = 17
    const val KEY_E: Int = 18
    const val KEY_R: Int = 19
    const val KEY_T: Int = 20
    const val KEY_Y: Int = 21
    const val KEY_U: Int = 22
    const val KEY_I: Int = 23
    const val KEY_O: Int = 24
    const val KEY_P: Int = 25
    const val KEY_LEFTBRACE: Int = 26
    const val KEY_RIGHTBRACE: Int = 27
    const val KEY_ENTER: Int = 28
    const val KEY_LEFTCTRL: Int = 29
    const val KEY_A: Int = 30
    const val KEY_S: Int = 31
    const val KEY_D: Int = 32
    const val KEY_F: Int = 33
    const val KEY_G: Int = 34
    const val KEY_H: Int = 35
    const val KEY_J: Int = 36
    const val KEY_K: Int = 37
    const val KEY_L: Int = 38
    const val KEY_SEMICOLON: Int = 39
    const val KEY_APOSTROPHE: Int = 40
    const val KEY_GRAVE: Int = 41
    const val KEY_LEFTSHIFT: Int = 42
    const val KEY_BACKSLASH: Int = 43
    const val KEY_Z: Int = 44
    const val KEY_X: Int = 45
    const val KEY_C: Int = 46
    const val KEY_V: Int = 47
    const val KEY_B: Int = 48
    const val KEY_N: Int = 49
    const val KEY_M: Int = 50
    const val KEY_COMMA: Int = 51
    const val KEY_DOT: Int = 52
    const val KEY_SLASH: Int = 53
    const val KEY_LEFTALT: Int = 56
    const val KEY_SPACE: Int = 57
    const val KEY_F5: Int = 63
    const val KEY_UP: Int = 103
    const val KEY_PAGEUP: Int = 104
    const val KEY_LEFT: Int = 105
    const val KEY_RIGHT: Int = 106
    const val KEY_DOWN: Int = 108
    const val KEY_PAGEDOWN: Int = 109
    const val KEY_LEFTMETA: Int = 125

    fun evdevKeyForAscii(ch: Char): Int? =
        when (ch.lowercaseChar()) {
            'a' -> KEY_A
            'b' -> KEY_B
            'c' -> KEY_C
            'd' -> KEY_D
            'e' -> KEY_E
            'f' -> KEY_F
            'g' -> KEY_G
            'h' -> KEY_H
            'i' -> KEY_I
            'j' -> KEY_J
            'k' -> KEY_K
            'l' -> KEY_L
            'm' -> KEY_M
            'n' -> KEY_N
            'o' -> KEY_O
            'p' -> KEY_P
            'q' -> KEY_Q
            'r' -> KEY_R
            's' -> KEY_S
            't' -> KEY_T
            'u' -> KEY_U
            'v' -> KEY_V
            'w' -> KEY_W
            'x' -> KEY_X
            'y' -> KEY_Y
            'z' -> KEY_Z
            '1' -> KEY_1
            '2' -> KEY_2
            '3' -> KEY_3
            '4' -> KEY_4
            '5' -> KEY_5
            '6' -> KEY_6
            '7' -> KEY_7
            '8' -> KEY_8
            '9' -> KEY_9
            '0' -> KEY_0
            '-' -> KEY_MINUS
            '=' -> KEY_EQUAL
            '[' -> KEY_LEFTBRACE
            ']' -> KEY_RIGHTBRACE
            ';' -> KEY_SEMICOLON
            '\'' -> KEY_APOSTROPHE
            '`' -> KEY_GRAVE
            '\\' -> KEY_BACKSLASH
            ',' -> KEY_COMMA
            '.' -> KEY_DOT
            '/' -> KEY_SLASH
            ' ' -> KEY_SPACE
            '\t' -> KEY_TAB
            '\n' -> KEY_ENTER
            else -> null
        }
}

sealed interface SteeringOutput {
    data class Move(val rightFixed: Int, val downFixed: Int) : SteeringOutput

    data class Button(val code: Int, val isDown: Boolean) : SteeringOutput

    data class Scroll(val rightFixed: Int, val downFixed: Int, val isOver: Boolean) : SteeringOutput

    data class Key(val code: Int, val isDown: Boolean) : SteeringOutput

    data class Typed(val text: String) : SteeringOutput
}
