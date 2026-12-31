package com.minispot.app.ui

import android.graphics.Color
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color as ComposeColor

fun parseHexColor(hex: String, fallback: Long = 0xFF7C5CFF): ComposeColor {
    val clean = hex.trim().removePrefix("#")
    val value = clean.toLongOrNull(16)?.let { if (clean.length == 6) it or 0xFF000000 else it } ?: fallback
    return ComposeColor(value)
}

fun formatTime(ms: Long): String {
    if (ms <= 0) return "0:00"
    val total = ms / 1000
    val h = total / 3600
    val m = (total % 3600) / 60
    val s = total % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
}

fun formatDuration(seconds: Int): String {
    if (seconds <= 0) return ""
    val h = seconds / 3600
    val m = (seconds % 3600) / 60
    val s = seconds % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
}

fun formatBytes(bytes: Long): String = when {
    bytes >= 1024L * 1024 * 1024 -> "%.1f ГБ".format(bytes / (1024.0 * 1024 * 1024))
    bytes >= 1024L * 1024 -> "%.1f МБ".format(bytes / (1024.0 * 1024))
    bytes >= 1024 -> "%.0f КБ".format(bytes / 1024.0)
    else -> "$bytes Б"
}

@Composable
fun MinispotTheme(theme: String, accentHex: String, content: @Composable () -> Unit) {
    val dark = when (theme) {
        "light" -> false
        "dark" -> true
        else -> isSystemInDarkTheme()
    }
    val accent = parseHexColor(accentHex)
    val scheme = if (dark) {
        darkColorScheme(
            primary = accent,
            onPrimary = ComposeColor.White,
            secondary = accent,
            background = ComposeColor(0xFF0B0D12),
            surface = ComposeColor(0xFF12151D),
            surfaceVariant = ComposeColor(0xFF1B1F2A),
            onBackground = ComposeColor(0xFFE9EAF0),
            onSurface = ComposeColor(0xFFE9EAF0),
            onSurfaceVariant = ComposeColor(0xFF9AA0B4),
            outline = ComposeColor(0xFF2A3040),
            error = ComposeColor(0xFFFF6B6B),
        )
    } else {
        lightColorScheme(
            primary = accent,
            onPrimary = ComposeColor.White,
            secondary = accent,
            background = ComposeColor(0xFFF6F6FA),
            surface = ComposeColor(0xFFFFFFFF),
            surfaceVariant = ComposeColor(0xFFECEDF4),
            onBackground = ComposeColor(0xFF16181F),
            onSurface = ComposeColor(0xFF16181F),
            onSurfaceVariant = ComposeColor(0xFF5A6075),
            outline = ComposeColor(0xFFD5D8E3),
            error = ComposeColor(0xFFD32F2F),
        )
    }
    MaterialTheme(colorScheme = scheme, content = content)
}

@Suppress("unused")
private fun unusedAndroidColor() = Color.TRANSPARENT
