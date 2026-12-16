package dev.fetchx.app.settings

import org.junit.Assert.assertEquals
import org.junit.Test

class AppPreferencesTest {
    @Test
    fun legacyRedAccentUsesMutedRedAndPreservesOtherValues() {
        assertEquals(
            AppPreferences.ACCENT_RED,
            AppPreferences.normalizeAccentColor(0xFFE74C3CL),
        )
        assertEquals(
            AppPreferences.ACCENT_DEFAULT,
            AppPreferences.normalizeAccentColor(AppPreferences.ACCENT_DEFAULT),
        )
        assertEquals(
            0xFF4A90D9L,
            AppPreferences.normalizeAccentColor(0xFF4A90D9L),
        )
    }

    @Test
    fun sponsorBlockCategoriesAcceptOnlyKnownUniqueCategories() {
        assertEquals(true, AppPreferences.isValidSponsorBlockCategories(""))
        assertEquals(true, AppPreferences.isValidSponsorBlockCategories("sponsor, intro"))
        assertEquals(false, AppPreferences.isValidSponsorBlockCategories("sponsor,unknown"))
        assertEquals(false, AppPreferences.isValidSponsorBlockCategories("sponsor,sponsor"))
        assertEquals(false, AppPreferences.isValidSponsorBlockCategories("sponsor,"))
    }
}
