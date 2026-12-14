package dev.fetchx.browser

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CornerBasedShape
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.Colors
import androidx.compose.material.LinearProgressIndicator as MaterialLinearProgressIndicator
import androidx.compose.material.ModalBottomSheetLayout as MaterialModalBottomSheetLayout
import androidx.compose.material.ModalBottomSheetValue
import androidx.compose.material.MaterialTheme as ComposeMaterialTheme
import androidx.compose.material.TextFieldColors
import androidx.compose.material.TextFieldDefaults
import androidx.compose.material.Shapes
import androidx.compose.material.Surface as MaterialSurface
import androidx.compose.material.Typography
import androidx.compose.material.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Immutable
internal data class BrowserColorScheme(
    val primary: Color,
    val onPrimary: Color,
    val primaryContainer: Color,
    val onPrimaryContainer: Color,
    val secondary: Color,
    val secondaryContainer: Color,
    val onSecondaryContainer: Color,
    val tertiary: Color,
    val tertiaryContainer: Color,
    val onTertiaryContainer: Color,
    val background: Color,
    val onBackground: Color,
    val surface: Color,
    val onSurface: Color,
    val surfaceVariant: Color,
    val onSurfaceVariant: Color,
    val outlineVariant: Color,
    val error: Color,
    val onError: Color,
    val errorContainer: Color,
    val onErrorContainer: Color,
    val scrim: Color,
    val surfaceContainerLow: Color,
    val surfaceContainer: Color,
    val surfaceContainerHigh: Color,
    val surfaceContainerHighest: Color,
)

@Immutable
internal data class BrowserTypography(
    val displayLarge: TextStyle,
    val displayMedium: TextStyle,
    val displaySmall: TextStyle,
    val headlineLarge: TextStyle,
    val headlineMedium: TextStyle,
    val headlineSmall: TextStyle,
    val titleLarge: TextStyle,
    val titleMedium: TextStyle,
    val titleSmall: TextStyle,
    val bodyLarge: TextStyle,
    val bodyMedium: TextStyle,
    val bodySmall: TextStyle,
    val labelLarge: TextStyle,
    val labelMedium: TextStyle,
    val labelSmall: TextStyle,
)

@Immutable
internal data class BrowserShapeScheme(
    val extraSmall: CornerBasedShape,
    val small: CornerBasedShape,
    val medium: CornerBasedShape,
    val large: CornerBasedShape,
    val extraLarge: CornerBasedShape,
)

private val BrowserBaseTypography = run {
    val sans = FontFamily.SansSerif
    BrowserTypography(
        displayLarge = TextStyle(fontFamily = sans, fontSize = 56.sp, lineHeight = 64.sp, fontWeight = FontWeight.Normal),
        displayMedium = TextStyle(fontFamily = sans, fontSize = 48.sp, lineHeight = 56.sp, fontWeight = FontWeight.Normal),
        displaySmall = TextStyle(fontFamily = sans, fontSize = 40.sp, lineHeight = 48.sp, fontWeight = FontWeight.Normal),
        headlineLarge = TextStyle(fontFamily = sans, fontSize = 32.sp, lineHeight = 40.sp, fontWeight = FontWeight.Normal),
        headlineMedium = TextStyle(fontFamily = sans, fontSize = 28.sp, lineHeight = 36.sp, fontWeight = FontWeight.Normal),
        headlineSmall = TextStyle(fontFamily = sans, fontSize = 24.sp, lineHeight = 32.sp, fontWeight = FontWeight.Normal),
        titleLarge = TextStyle(fontFamily = sans, fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.Medium),
        titleMedium = TextStyle(fontFamily = sans, fontSize = 16.sp, lineHeight = 24.sp, fontWeight = FontWeight.Medium),
        titleSmall = TextStyle(fontFamily = sans, fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium),
        bodyLarge = TextStyle(fontFamily = sans, fontSize = 16.sp, lineHeight = 24.sp),
        bodyMedium = TextStyle(fontFamily = sans, fontSize = 14.sp, lineHeight = 20.sp),
        bodySmall = TextStyle(fontFamily = sans, fontSize = 12.sp, lineHeight = 16.sp),
        labelLarge = TextStyle(fontFamily = sans, fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium),
        labelMedium = TextStyle(fontFamily = sans, fontSize = 12.sp, lineHeight = 16.sp, fontWeight = FontWeight.Medium),
        labelSmall = TextStyle(fontFamily = sans, fontSize = 11.sp, lineHeight = 14.sp, fontWeight = FontWeight.Medium),
    )
}

private val BrowserBaseShapes = BrowserShapeScheme(
    extraSmall = RoundedCornerShape(4.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(12.dp),
    large = RoundedCornerShape(16.dp),
    extraLarge = RoundedCornerShape(24.dp),
)

private val LocalBrowserColors = staticCompositionLocalOf {
    browserColors(darkTheme = true, accent = Color(0xFF294537))
}
private val LocalBrowserTypography = staticCompositionLocalOf { BrowserBaseTypography }
private val LocalBrowserShapes = staticCompositionLocalOf { BrowserBaseShapes }

internal object BrowserTheme {
    val colorScheme: BrowserColorScheme
        @Composable get() = LocalBrowserColors.current
    val typography: BrowserTypography
        @Composable get() = LocalBrowserTypography.current
    val shapes: BrowserShapeScheme
        @Composable get() = LocalBrowserShapes.current
}

@Composable
fun FetchXBrowserTheme(
    seedColor: Long = 0xFF294537L,
    content: @Composable () -> Unit,
) {
    val darkTheme = isSystemInDarkTheme()
    val accent = Color(seedColor)
    val colors = remember(darkTheme, accent) { browserColors(darkTheme, accent) }
    val materialColors = remember(colors, darkTheme) {
        Colors(
            primary = colors.primary,
            primaryVariant = colors.primaryContainer,
            secondary = colors.secondary,
            secondaryVariant = colors.secondaryContainer,
            background = colors.background,
            surface = colors.surface,
            error = colors.error,
            onPrimary = colors.onPrimary,
            onSecondary = colors.onSurface,
            onBackground = colors.onBackground,
            onSurface = colors.onSurface,
            onError = colors.onError,
            isLight = !darkTheme,
        )
    }
    val materialTypography = remember {
        Typography(
            h1 = BrowserBaseTypography.displayLarge,
            h2 = BrowserBaseTypography.displayMedium,
            h3 = BrowserBaseTypography.displaySmall,
            h4 = BrowserBaseTypography.headlineLarge,
            h5 = BrowserBaseTypography.headlineMedium,
            h6 = BrowserBaseTypography.titleLarge,
            subtitle1 = BrowserBaseTypography.titleMedium,
            subtitle2 = BrowserBaseTypography.titleSmall,
            body1 = BrowserBaseTypography.bodyLarge,
            body2 = BrowserBaseTypography.bodyMedium,
            button = BrowserBaseTypography.labelLarge,
            caption = BrowserBaseTypography.bodySmall,
            overline = BrowserBaseTypography.labelSmall,
        )
    }
    val materialShapes = remember {
        Shapes(
            small = BrowserBaseShapes.small,
            medium = BrowserBaseShapes.medium,
            large = BrowserBaseShapes.large,
        )
    }

    CompositionLocalProvider(
        LocalBrowserColors provides colors,
        LocalBrowserTypography provides BrowserBaseTypography,
        LocalBrowserShapes provides BrowserBaseShapes,
    ) {
        ComposeMaterialTheme(
            colors = materialColors,
            typography = materialTypography,
            shapes = materialShapes,
            content = content,
        )
    }
}

@Composable
internal fun Surface(
    modifier: Modifier = Modifier,
    shape: Shape = BrowserTheme.shapes.medium,
    color: Color = BrowserTheme.colorScheme.surface,
    contentColor: Color = BrowserTheme.colorScheme.onSurface,
    border: BorderStroke? = null,
    tonalElevation: Dp = 0.dp,
    shadowElevation: Dp = tonalElevation,
    enabled: Boolean = true,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val clickableModifier = if (onClick == null) {
        Modifier
    } else {
        Modifier.clickable(
            enabled = enabled,
            role = Role.Button,
            onClick = onClick,
        )
    }
    val elevation = maxOf(shadowElevation, tonalElevation)
    MaterialSurface(
        modifier = modifier.then(clickableModifier),
        shape = shape,
        color = color,
        contentColor = contentColor,
        border = border,
        elevation = elevation,
        content = content,
    )
}

@Composable
internal fun DropdownMenuItem(
    text: @Composable () -> Unit,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    leadingIcon: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        leadingIcon?.invoke()
        Box(modifier = Modifier.weight(1f)) { text() }
        trailingIcon?.invoke()
    }
}

@Composable
internal fun AlertDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    dismissButton: (@Composable () -> Unit)? = null,
    title: (@Composable () -> Unit)? = null,
    text: (@Composable () -> Unit)? = null,
    icon: (@Composable () -> Unit)? = null,
    properties: DialogProperties = DialogProperties(),
    containerColor: Color = BrowserTheme.colorScheme.surface,
    contentColor: Color = BrowserTheme.colorScheme.onSurface,
) {
    Dialog(
        onDismissRequest = onDismissRequest,
        properties = properties,
    ) {
        MaterialSurface(
            modifier = modifier.fillMaxWidth(),
            shape = BrowserTheme.shapes.large,
            color = containerColor,
            contentColor = contentColor,
            elevation = 8.dp,
        ) {
            Column(
                modifier = Modifier.padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                if (icon != null || title != null) {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        icon?.invoke()
                        title?.invoke()
                    }
                }
                text?.invoke()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    dismissButton?.invoke()
                    confirmButton()
                }
            }
        }
    }
}

@Composable
internal fun browserOutlinedTextFieldColors(
    focusedBorderColor: Color = BrowserTheme.colorScheme.primary,
    unfocusedBorderColor: Color = BrowserTheme.colorScheme.outlineVariant,
    focusedContainerColor: Color = BrowserTheme.colorScheme.surface,
    focusedTextColor: Color = BrowserTheme.colorScheme.onSurface,
): TextFieldColors = TextFieldDefaults.outlinedTextFieldColors(
    textColor = focusedTextColor,
    disabledTextColor = BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
    backgroundColor = focusedContainerColor,
    cursorColor = BrowserTheme.colorScheme.primary,
    focusedBorderColor = focusedBorderColor,
    unfocusedBorderColor = unfocusedBorderColor,
)

@Composable
internal fun LinearProgressIndicator(
    progress: (() -> Float)? = null,
    modifier: Modifier = Modifier,
    color: Color = BrowserTheme.colorScheme.primary,
    backgroundColor: Color = BrowserTheme.colorScheme.surfaceVariant,
) {
    if (progress == null) {
        MaterialLinearProgressIndicator(
            modifier = modifier,
            color = color,
            backgroundColor = backgroundColor,
        )
    } else {
        MaterialLinearProgressIndicator(
            progress = progress().coerceIn(0f, 1f),
            modifier = modifier,
            color = color,
            backgroundColor = backgroundColor,
        )
    }
}

@Composable
internal fun BadgedBox(
    modifier: Modifier = Modifier,
    badge: @Composable BoxScope.() -> Unit,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(modifier = modifier) {
        content()
        Box(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset(x = 4.dp, y = (-4).dp),
            content = badge,
        )
    }
}

@Composable
internal fun Badge(content: @Composable () -> Unit) {
    Surface(
        shape = CircleShape,
        color = BrowserTheme.colorScheme.error,
        contentColor = BrowserTheme.colorScheme.onError,
    ) {
        Box(
            modifier = Modifier
                .defaultMinSize(minWidth = 16.dp, minHeight = 16.dp)
                .padding(horizontal = 4.dp),
            contentAlignment = Alignment.Center,
        ) {
            content()
        }
    }
}

@OptIn(androidx.compose.material.ExperimentalMaterialApi::class)
@Composable
internal fun ModalBottomSheet(
    onDismissRequest: () -> Unit,
    modifier: Modifier = Modifier,
    dragHandle: (@Composable () -> Unit)? = {
        Surface(
            modifier = Modifier
                .padding(top = 12.dp, bottom = 8.dp)
                .width(32.dp)
                .heightIn(min = 4.dp),
            shape = CircleShape,
            color = BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f),
        ) {}
    },
    shape: Shape = BrowserTheme.shapes.extraLarge,
    containerColor: Color = BrowserTheme.colorScheme.surface,
    contentColor: Color = BrowserTheme.colorScheme.onSurface,
    scrimColor: Color = BrowserTheme.colorScheme.scrim,
    content: @Composable ColumnScope.() -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(
        initialValue = ModalBottomSheetValue.Expanded,
        confirmValueChange = { nextValue ->
            if (nextValue == ModalBottomSheetValue.Hidden) onDismissRequest()
            true
        },
        skipHalfExpanded = true,
    )
    MaterialModalBottomSheetLayout(
        modifier = modifier,
        sheetState = sheetState,
        sheetShape = shape,
        sheetElevation = 4.dp,
        sheetBackgroundColor = containerColor,
        scrimColor = scrimColor,
        sheetContentColor = contentColor,
        sheetGesturesEnabled = true,
        sheetContent = {
            dragHandle?.invoke()
            content()
        },
        content = {},
    )
}

private fun browserColors(darkTheme: Boolean, accent: Color): BrowserColorScheme {
    val onAccent = if (accent.luminance() > 0.179f) Color(0xFF17251C) else Color.White
    return if (darkTheme) {
        BrowserColorScheme(
            primary = accent,
            onPrimary = onAccent,
            primaryContainer = Color(0xFF294537),
            onPrimaryContainer = Color(0xFFE4EFE6),
            secondary = Color(0xFFC9CEC6),
            secondaryContainer = Color(0xFF272D28),
            onSecondaryContainer = Color(0xFFE8ECE7),
            tertiary = Color(0xFF9ABBA3),
            tertiaryContainer = Color(0xFF294537),
            onTertiaryContainer = Color(0xFFE4EFE6),
            background = Color(0xFF141714),
            onBackground = Color(0xFFF1F1E9),
            surface = Color(0xFF1B1F1A),
            onSurface = Color(0xFFF1F1E9),
            surfaceVariant = Color(0xFF292E28),
            onSurfaceVariant = Color(0xFFC9CEC6),
            outlineVariant = Color(0xFF373D36),
            error = Color(0xFFE2A18B),
            onError = Color(0xFF2A1712),
            errorContainer = Color(0xFF493027),
            onErrorContainer = Color(0xFFFFE6DC),
            scrim = Color.Black.copy(alpha = 0.62f),
            surfaceContainerLow = Color(0xFF1B1F1A),
            surfaceContainer = Color(0xFF222720),
            surfaceContainerHigh = Color(0xFF292E28),
            surfaceContainerHighest = Color(0xFF30362F),
        )
    } else {
        BrowserColorScheme(
            primary = accent,
            onPrimary = onAccent,
            primaryContainer = Color(0xFFE8ECE4),
            onPrimaryContainer = Color(0xFF20352B),
            secondary = Color(0xFF536257),
            secondaryContainer = Color(0xFFEFEBE2),
            onSecondaryContainer = Color(0xFF29362D),
            tertiary = Color(0xFF42624E),
            tertiaryContainer = Color(0xFFE8ECE4),
            onTertiaryContainer = Color(0xFF20352B),
            background = Color(0xFFF5F2EA),
            onBackground = Color(0xFF20352B),
            surface = Color(0xFFFBFAF6),
            onSurface = Color(0xFF20352B),
            surfaceVariant = Color(0xFFEFEBE2),
            onSurfaceVariant = Color(0xFF536257),
            outlineVariant = Color(0xFFD8D6CC),
            error = Color(0xFFA24E32),
            onError = Color.White,
            errorContainer = Color(0xFFF5E9E3),
            onErrorContainer = Color(0xFF552C1F),
            scrim = Color.Black.copy(alpha = 0.42f),
            surfaceContainerLow = Color(0xFFF5F2EA),
            surfaceContainer = Color(0xFFEFEBE2),
            surfaceContainerHigh = Color(0xFFE9E5DA),
            surfaceContainerHighest = Color(0xFFDFDCD1),
        )
    }
}
