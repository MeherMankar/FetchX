package dev.fetchx.app.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp

private val FetchXDarkColorScheme = darkColorScheme(
    primary = Color(0xFF9ABBA3),
    onPrimary = Color(0xFF17251C),
    primaryContainer = Color(0xFF294537),
    onPrimaryContainer = Color(0xFFE4EFE6),
    secondary = Color(0xFFC9CEC6),
    onSecondary = Color(0xFF171B18),
    secondaryContainer = Color(0xFF272D28),
    onSecondaryContainer = Color(0xFFE8ECE7),
    tertiary = Color(0xFF9ABBA3),
    onTertiary = Color(0xFF17251C),
    tertiaryContainer = Color(0xFF294537),
    onTertiaryContainer = Color(0xFFE4EFE6),
    background = Color(0xFF141714),
    onBackground = Color(0xFFF1F1E9),
    surface = Color(0xFF1B1F1A),
    onSurface = Color(0xFFF1F1E9),
    surfaceVariant = Color(0xFF292E28),
    onSurfaceVariant = Color(0xFFC9CEC6),
    outline = Color(0xFF929A8F),
    outlineVariant = Color(0xFF373D36),
    error = Color(0xFFE2A18B),
    onError = Color(0xFF2A1712),
    errorContainer = Color(0xFF493027),
    onErrorContainer = Color(0xFFFFE6DC),
    surfaceContainerLowest = Color(0xFF141714),
    surfaceContainerLow = Color(0xFF1B1F1A),
    surfaceContainer = Color(0xFF222720),
    surfaceContainerHigh = Color(0xFF292E28),
    surfaceContainerHighest = Color(0xFF30362F),
)

private val FetchXLightColorScheme = lightColorScheme(
    primary = Color(0xFF294537),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFE8ECE4),
    onPrimaryContainer = Color(0xFF20352B),
    secondary = Color(0xFF536257),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFEFEBE2),
    onSecondaryContainer = Color(0xFF29362D),
    tertiary = Color(0xFF42624E),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFE8ECE4),
    onTertiaryContainer = Color(0xFF20352B),
    background = Color(0xFFF5F2EA),
    onBackground = Color(0xFF20352B),
    surface = Color(0xFFFBFAF6),
    onSurface = Color(0xFF20352B),
    surfaceVariant = Color(0xFFEFEBE2),
    onSurfaceVariant = Color(0xFF536257),
    outline = Color(0xFF747D73),
    outlineVariant = Color(0xFFD8D6CC),
    error = Color(0xFFA24E32),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFF5E9E3),
    onErrorContainer = Color(0xFF552C1F),
    surfaceContainerLowest = Color(0xFFFBFAF6),
    surfaceContainerLow = Color(0xFFF5F2EA),
    surfaceContainer = Color(0xFFEFEBE2),
    surfaceContainerHigh = Color(0xFFE9E5DA),
    surfaceContainerHighest = Color(0xFFDFDCD1),
)

private val FetchXShapes = Shapes(
    extraSmall = RoundedCornerShape(4.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(10.dp),
    large = RoundedCornerShape(14.dp),
    extraLarge = RoundedCornerShape(20.dp),
)

@Composable
fun FetchXTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    seedColor: Color? = null,
    content: @Composable () -> Unit,
) {
    val colorScheme = when {
        seedColor != null -> {
            val onAccent = if (seedColor.luminance() > 0.179f) {
                Color(0xFF161616)
            } else {
                Color.White
            }
            if (darkTheme) {
                FetchXDarkColorScheme.copy(
                    primary = seedColor,
                    onPrimary = onAccent,
                    primaryContainer = lerp(Color(0xFF29362D), seedColor, 0.36f),
                    onPrimaryContainer = Color(0xFFF4F4F4),
                )
            } else {
                FetchXLightColorScheme.copy(
                    primary = seedColor,
                    onPrimary = onAccent,
                    primaryContainer = lerp(Color(0xFFFBFAF6), seedColor, 0.12f),
                    onPrimaryContainer = Color(0xFF161616),
                )
            }
        }
        darkTheme -> FetchXDarkColorScheme
        else -> FetchXLightColorScheme
    }

    MaterialTheme(
        colorScheme = colorScheme,
        shapes = FetchXShapes,
        content = content,
    )
}
