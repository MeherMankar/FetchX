package dev.fetchx.browser

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.mozilla.geckoview.ContentBlocking
import org.mozilla.geckoview.GeckoRuntimeSettings
import java.net.URI
import java.util.Locale

data class PrivacySettings(
    val geckoTrackingProtectionEnabled: Boolean = false,
    val uBlockOriginEnabled: Boolean = true,
    val fingerprintingProtectionEnabled: Boolean = false, // off by default — causes significant slowdown
    val cryptominingProtectionEnabled: Boolean = true,
    val thirdPartyCookieIsolationEnabled: Boolean = false, // off by default — breaks many sites
    val httpsOnlyEnabled: Boolean = false,
)

internal data class StoredPrivacySettings(
    val legacyAdBlockingEnabled: Boolean? = null,
    val geckoTrackingProtectionEnabled: Boolean? = null,
    val uBlockOriginEnabled: Boolean? = null,
    val fingerprintingProtectionEnabled: Boolean? = null,
    val cryptominingProtectionEnabled: Boolean? = null,
    val thirdPartyCookieIsolationEnabled: Boolean? = null,
    val httpsOnlyEnabled: Boolean? = null,
)

internal fun restorePrivacySettings(stored: StoredPrivacySettings): PrivacySettings? {
    if (
        stored.legacyAdBlockingEnabled == null &&
        stored.geckoTrackingProtectionEnabled == null &&
        stored.uBlockOriginEnabled == null &&
        stored.fingerprintingProtectionEnabled == null &&
        stored.cryptominingProtectionEnabled == null &&
        stored.thirdPartyCookieIsolationEnabled == null &&
        stored.httpsOnlyEnabled == null
    ) {
        return null
    }

    val defaults = PrivacySettings()
    val legacyFallback = stored.legacyAdBlockingEnabled ?: stored.geckoTrackingProtectionEnabled
    return PrivacySettings(
        geckoTrackingProtectionEnabled = stored.geckoTrackingProtectionEnabled
            ?: legacyFallback
            ?: defaults.geckoTrackingProtectionEnabled,
        uBlockOriginEnabled = stored.uBlockOriginEnabled
            ?: legacyFallback
            ?: defaults.uBlockOriginEnabled,
        fingerprintingProtectionEnabled = stored.fingerprintingProtectionEnabled
            ?: defaults.fingerprintingProtectionEnabled,
        cryptominingProtectionEnabled = stored.cryptominingProtectionEnabled
            ?: defaults.cryptominingProtectionEnabled,
        thirdPartyCookieIsolationEnabled = stored.thirdPartyCookieIsolationEnabled
            ?: defaults.thirdPartyCookieIsolationEnabled,
        httpsOnlyEnabled = stored.httpsOnlyEnabled ?: defaults.httpsOnlyEnabled,
    )
}

internal enum class SiteConnectionStatus {
    HTTPS,
    HTTP,
    UNKNOWN,
}

internal fun siteConnectionStatus(url: String): SiteConnectionStatus {
    val scheme = runCatching { URI(url).scheme?.lowercase(Locale.ROOT) }.getOrNull()
    return when (scheme) {
        "https" -> SiteConnectionStatus.HTTPS
        "http" -> SiteConnectionStatus.HTTP
        else -> SiteConnectionStatus.UNKNOWN
    }
}

class PrivacyController(initialSettings: PrivacySettings = PrivacySettings()) {
    private val lock = Any()
    private val _settings = MutableStateFlow(initialSettings)

    val settings: StateFlow<PrivacySettings> = _settings.asStateFlow()

    @Volatile
    var onSettingsChanged: (() -> Unit)? = null

    fun setGeckoTrackingProtectionEnabled(enabled: Boolean) =
        update { it.copy(geckoTrackingProtectionEnabled = enabled) }

    fun setUBlockOriginEnabled(enabled: Boolean) =
        update { it.copy(uBlockOriginEnabled = enabled) }

    fun setAdBlockingEnabled(enabled: Boolean) =
        setGeckoTrackingProtectionEnabled(enabled)

    fun setFingerprintingProtectionEnabled(enabled: Boolean) =
        update { it.copy(fingerprintingProtectionEnabled = enabled) }

    fun setCryptominingProtectionEnabled(enabled: Boolean) =
        update { it.copy(cryptominingProtectionEnabled = enabled) }

    fun setThirdPartyCookieIsolationEnabled(enabled: Boolean) =
        update { it.copy(thirdPartyCookieIsolationEnabled = enabled) }

    fun setHttpsOnlyEnabled(enabled: Boolean) =
        update { it.copy(httpsOnlyEnabled = enabled) }

    private fun update(transform: (PrivacySettings) -> PrivacySettings) {
        val changed = synchronized(lock) {
            val updated = transform(_settings.value)
            if (updated == _settings.value) {
                false
            } else {
                _settings.value = updated
                true
            }
        }
        if (changed) onSettingsChanged?.invoke()
    }
}

internal data class GeckoPrivacyConfiguration(
    val antiTrackingCategories: Int,
    val fingerprintingProtectionEnabled: Boolean,
    val cookieBehavior: Int,
    val allowInsecureConnections: Int,
)

internal fun geckoPrivacyConfiguration(
    trackerBlockingEnabled: Boolean,
    settings: PrivacySettings,
): GeckoPrivacyConfiguration {
    var categories = if (trackerBlockingEnabled && settings.geckoTrackingProtectionEnabled) {
        trackerAntiTrackingCategories(enabled = true)
    } else {
        ContentBlocking.AntiTracking.NONE
    }
    if (settings.fingerprintingProtectionEnabled) {
        categories = categories or ContentBlocking.AntiTracking.FINGERPRINTING
    }
    if (settings.cryptominingProtectionEnabled) {
        categories = categories or ContentBlocking.AntiTracking.CRYPTOMINING
    }

    return GeckoPrivacyConfiguration(
        antiTrackingCategories = categories,
        fingerprintingProtectionEnabled = settings.fingerprintingProtectionEnabled,
        cookieBehavior = if (settings.thirdPartyCookieIsolationEnabled) {
            ContentBlocking.CookieBehavior.ACCEPT_FIRST_PARTY_AND_ISOLATE_OTHERS
        } else {
            ContentBlocking.CookieBehavior.ACCEPT_ALL
        },
        allowInsecureConnections = if (settings.httpsOnlyEnabled) {
            GeckoRuntimeSettings.HTTPS_ONLY
        } else {
            GeckoRuntimeSettings.ALLOW_ALL
        },
    )
}
