package org.vde.phone.ui.theme

import android.app.Activity
import android.content.ContextWrapper
import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat

val VdeFallbackDarkColorScheme =
    darkColorScheme(
        primary = Color(0xFF99D4A3),
        onPrimary = Color(0xFF003918),
        primaryContainer = Color(0xFF18512B),
        onPrimaryContainer = Color(0xFFB4F1BD),
        secondary = Color(0xFFB7CCB7),
        onSecondary = Color(0xFF233426),
        secondaryContainer = Color(0xFF394B3B),
        onSecondaryContainer = Color(0xFFD3E8D2),
        tertiary = Color(0xFFA2CED8),
        onTertiary = Color(0xFF03363E),
        tertiaryContainer = Color(0xFF204D55),
        onTertiaryContainer = Color(0xFFBDEAF5),
        error = Color(0xFFFFB4AB),
        onError = Color(0xFF690005),
        errorContainer = Color(0xFF93000A),
        onErrorContainer = Color(0xFFFFDAD6),
        background = Color(0xFF101510),
        onBackground = Color(0xFFDFE4DC),
        surface = Color(0xFF101510),
        onSurface = Color(0xFFDFE4DC),
        surfaceVariant = Color(0xFF414941),
        onSurfaceVariant = Color(0xFFC1C9BE),
        surfaceContainerLowest = Color(0xFF0B0F0B),
        surfaceContainerLow = Color(0xFF181D18),
        surfaceContainer = Color(0xFF1C211C),
        surfaceContainerHigh = Color(0xFF262B26),
        surfaceContainerHighest = Color(0xFF313631),
        outline = Color(0xFF8B938A),
        outlineVariant = Color(0xFF414941),
        inverseSurface = Color(0xFFDFE4DC),
        inverseOnSurface = Color(0xFF2D322C),
    )

val VdeFallbackLightColorScheme =
    lightColorScheme(
        primary = Color(0xFF8C4F26),
        onPrimary = Color(0xFFFFFFFF),
        primaryContainer = Color(0xFFFFDBC8),
        onPrimaryContainer = Color(0xFF6F3811),
        secondary = Color(0xFF765847),
        onSecondary = Color(0xFFFFFFFF),
        secondaryContainer = Color(0xFFFFDBC8),
        onSecondaryContainer = Color(0xFF5C4131),
        tertiary = Color(0xFF626033),
        onTertiary = Color(0xFFFFFFFF),
        tertiaryContainer = Color(0xFFE8E5AC),
        onTertiaryContainer = Color(0xFF4A491E),
        error = Color(0xFFBA1A1A),
        onError = Color(0xFFFFFFFF),
        errorContainer = Color(0xFFFFDAD6),
        onErrorContainer = Color(0xFF93000A),
        background = Color(0xFFFFF8F5),
        onBackground = Color(0xFF221A15),
        surface = Color(0xFFFFF8F5),
        onSurface = Color(0xFF221A15),
        surfaceVariant = Color(0xFFD7C2B8),
        onSurfaceVariant = Color(0xFF52443C),
        surfaceContainerLowest = Color(0xFFFFFFFF),
        surfaceContainerLow = Color(0xFFFFF1EA),
        surfaceContainer = Color(0xFFFCEAE2),
        surfaceContainerHigh = Color(0xFFF6E5DD),
        surfaceContainerHighest = Color(0xFFF0DFD7),
        outline = Color(0xFF85746B),
        outlineVariant = Color(0xFFD7C2B8),
        inverseSurface = Color(0xFF382E29),
        inverseOnSurface = Color(0xFFFFEDE5),
    )

val LocalVdeDarkTheme = compositionLocalOf { false }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun VdeTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    dynamicColor: Boolean = true,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val view = LocalView.current

    if (!view.isInEditMode) {
        SideEffect {
            setSystemBarLightIcons(context, view, lightBackground = !darkTheme)
        }
    }

    val colorScheme =
        when {
            dynamicColor && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> {
                if (darkTheme) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
            }

            darkTheme -> VdeFallbackDarkColorScheme
            else -> VdeFallbackLightColorScheme
        }

    CompositionLocalProvider(LocalVdeDarkTheme provides darkTheme) {
        MaterialExpressiveTheme(
            colorScheme = colorScheme,
            motionScheme = MotionScheme.expressive(),
            content = content,
        )
    }
}

fun setSystemBarLightIcons(
    context: android.content.Context,
    view: android.view.View,
    lightBackground: Boolean,
) {
    val window = findActivity(context)?.window ?: return
    val insetsController = WindowCompat.getInsetsController(window, view)

    insetsController.isAppearanceLightStatusBars = lightBackground
    insetsController.isAppearanceLightNavigationBars = lightBackground
}

private fun findActivity(context: android.content.Context): Activity? {
    var current = context

    while (current is ContextWrapper) {
        if (current is Activity) {
            return current
        }
        current = current.baseContext
    }

    return null
}
