package dev.fetchx.browser

import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import dev.fetchx.core.download.DownloadItem
import dev.fetchx.core.download.DownloadPriority
import dev.fetchx.core.download.DownloadState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class BrowserBottomBarInstrumentedTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun bottomBarKeepsFivePrimaryBrowserActions() {
        composeRule.setContent {
            FetchXBrowserTheme {
                BrowserBottomBar(
                    canGoBack = false,
                    tabCount = 1,
                    ongoingDownloadCount = 0,
                    onBack = {},
                    onHome = {},
                    onDownloads = {},
                    onTabs = {},
                    onMenu = {},
                )
            }
        }

        composeRule.onNodeWithContentDescription("Back").assertExists()
        composeRule.onNodeWithContentDescription("Home").assertExists()
        composeRule.onNodeWithContentDescription("Tabs, 1 tab").assertExists()
        composeRule.onNodeWithContentDescription("Downloads").assertExists()
        composeRule.onNodeWithContentDescription("Menu").assertExists()
        composeRule.onNodeWithContentDescription("Forward").assertDoesNotExist()
    }

    @Test
    fun tabsControlAnnouncesCurrentTabCount() {
        val tabCount = mutableStateOf(1)

        composeRule.setContent {
            FetchXBrowserTheme {
                BrowserBottomBar(
                    canGoBack = false,
                    tabCount = tabCount.value,
                    ongoingDownloadCount = 0,
                    onBack = {},
                    onHome = {},
                    onDownloads = {},
                    onTabs = {},
                    onMenu = {},
                )
            }
        }

        composeRule.onNodeWithContentDescription("Tabs, 1 tab").assertExists()
        composeRule.runOnIdle { tabCount.value = 3 }
        composeRule.onNodeWithContentDescription("Tabs, 3 tabs").assertExists()
    }

    @Test
    fun bottomBarButtonsInvokeTheirActions() {
        val actions = mutableStateListOf<String>()

        composeRule.setContent {
            FetchXBrowserTheme {
                BrowserBottomBar(
                    canGoBack = true,
                    tabCount = 1,
                    ongoingDownloadCount = 0,
                    onBack = { actions += "back" },
                    onHome = { actions += "home" },
                    onDownloads = { actions += "downloads" },
                    onTabs = { actions += "tabs" },
                    onMenu = { actions += "menu" },
                )
            }
        }

        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.onNodeWithContentDescription("Home").performClick()
        composeRule.onNodeWithContentDescription("Tabs, 1 tab").performClick()
        composeRule.onNodeWithContentDescription("Downloads").performClick()
        composeRule.onNodeWithContentDescription("Menu").performClick()

        composeRule.runOnIdle {
            assertEquals(
                listOf("back", "home", "tabs", "downloads", "menu"),
                actions.toList(),
            )
        }
    }

    @Test
    fun downloadStatusCanBeDismissedWithoutOpeningDownloads() {
        val isVisible = mutableStateOf(true)
        val didNavigateToDownloads = mutableStateOf(false)

        composeRule.setContent {
            FetchXBrowserTheme {
                if (isVisible.value) {
                    BrowserDownloadStatus(
                        item = DownloadItem(
                            id = "download-1",
                            fileName = "video.mp4",
                            url = "https://example.com/video.mp4",
                            destinationPath = "/downloads/video.mp4",
                            state = DownloadState.Active(
                                downloadedBytes = 10L,
                                totalBytes = 100L,
                                speedBytesPerSec = 5L,
                                etaSeconds = 18L,
                                segmentCount = 1,
                            ),
                            priority = DownloadPriority.NORMAL,
                            engine = "native",
                            mimeType = "video/mp4",
                            totalBytes = 100L,
                            createdAt = 0L,
                        ),
                        onClick = { didNavigateToDownloads.value = true },
                        onDismiss = { isVisible.value = false },
                    )
                }
            }
        }

        composeRule.onNodeWithContentDescription("Dismiss download status").performClick()
        composeRule.runOnIdle {
            assertFalse(isVisible.value)
            assertFalse(didNavigateToDownloads.value)
        }
    }
}
