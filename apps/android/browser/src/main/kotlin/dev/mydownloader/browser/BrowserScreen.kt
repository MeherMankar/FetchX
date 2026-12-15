package dev.fetchx.browser

import android.widget.Toast
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.BackHandler
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.material.DismissDirection
import androidx.compose.material.DismissValue
import androidx.compose.material.ButtonDefaults
import androidx.compose.material.DropdownMenu
import androidx.compose.material.ExperimentalMaterialApi
import androidx.compose.material.ExtendedFloatingActionButton
import androidx.compose.material.Icon
import androidx.compose.material.IconButton
import androidx.compose.material.LinearProgressIndicator
import androidx.compose.material.OutlinedTextField
import androidx.compose.material.Scaffold
import androidx.compose.material.Slider
import androidx.compose.material.SnackbarDuration
import androidx.compose.material.SnackbarHost
import androidx.compose.material.SnackbarHostState
import androidx.compose.material.SnackbarResult
import androidx.compose.material.Switch
import androidx.compose.material.Text
import androidx.compose.material.TextButton
import androidx.compose.material.rememberDismissState
import androidx.compose.material.SwipeToDismiss
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.Eco
import androidx.compose.material.icons.filled.Explore
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Bookmarks
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.DesktopWindows
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Extension
import androidx.compose.material.icons.filled.FindInPage
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.NorthWest
import androidx.compose.material.icons.filled.OpenInBrowser
import androidx.compose.material.icons.filled.OndemandVideo
import androidx.compose.material.icons.filled.Palette
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Security
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material.icons.filled.Storage
import androidx.compose.material.icons.filled.Update
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material.icons.filled.Workspaces
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.material.Divider as HorizontalDivider
import androidx.compose.material.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.fetchx.core.download.DownloadItem
import dev.fetchx.core.download.DownloadState
import androidx.lifecycle.viewmodel.compose.viewModel as composeViewModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoView
import java.util.Date

internal fun browserLoadingActionLabel(isLoading: Boolean): String =
    if (isLoading) "Stop" else "Reload"

internal fun browserLoadingActionDescription(isLoading: Boolean): String =
    if (isLoading) "Stop loading" else "Reload"

/**
 * Full-screen browser powered by GeckoView, with multi-tab support and history.
 *
 */
@OptIn(ExperimentalMaterialApi::class, ExperimentalLayoutApi::class)
@Composable
fun BrowserScreen(
    themeSeedColor: Long = 0xFF294537L,
    onThemeColorChange: (Long) -> Unit = {},
    homeRequest: Long = 0L,
    searchRequest: Long = 0L,
    tabsRequest: Long = 0L,
    onHomeRequestHandled: () -> Unit = {},
    onSearchRequestHandled: () -> Unit = {},
    onTabsRequestHandled: () -> Unit = {},
    showBrowserMenu: Boolean = false,
    onBrowserMenuDismiss: () -> Unit = {},
    onOpenBrowserMenu: () -> Unit = {},
    onOpenStorage: () -> Unit = {},
    onNavigateToDownloads: () -> Unit = {},
    onDownloadCurrentPage: (url: String, title: String) -> Unit = { _, _ -> },
    onInterceptBrowserDownload: suspend (url: String, filename: String?) -> Unit = { _, _ -> },
    ongoingDownloadCount: Int = 0,
    downloads: List<DownloadItem> = emptyList(),
    browserVersionName: String = "unknown",
    initialNavigateUrl: String? = null,
    viewModel: BrowserViewModel = composeViewModel(factory = BrowserViewModel.Factory),
) {
    val uiState by viewModel.uiState.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val coroutineScope = rememberCoroutineScope()
    val activeTab = uiState.activeTab
    val downloadStatusItems = downloads.filter { item ->
        item.state is DownloadState.Active ||
            item.state is DownloadState.Queued ||
            item.state is DownloadState.MetadataAcquiring ||
            item.state is DownloadState.Recovering ||
            item.state is DownloadState.Seeding
    }
    val downloadStatusIds = downloadStatusItems.map { it.id }.sorted()
    var isDownloadStatusDismissed by rememberSaveable(downloadStatusIds) { mutableStateOf(false) }
    val extensionPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri -> uri?.let(viewModel::installExtension) }
    val androidPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { results ->
        viewModel.resolveNextAndroidRuntimePermissionRequest(results)
    }
    val androidPermissionRequest = uiState.androidRuntimePermissionRequests.firstOrNull()
    LaunchedEffect(androidPermissionRequest?.id) {
        androidPermissionRequest?.let { request ->
            androidPermissionLauncher.launch(request.permissions.toTypedArray())
        }
    }
    val urlFocusRequester = remember { FocusRequester() }
    val keyboardController = LocalSoftwareKeyboardController.current
    var isUrlBarExpanded by rememberSaveable { mutableStateOf(false) }
    var internalShowMenu by rememberSaveable { mutableStateOf(false) }
    val isMenuVisible = showBrowserMenu || internalShowMenu
    val closeMenu = {
        internalShowMenu = false
        onBrowserMenuDismiss()
    }
    val openMenu = {
        internalShowMenu = true
        onOpenBrowserMenu()
    }
    var showBrowserUpdates by rememberSaveable { mutableStateOf(false) }

    BackHandler(enabled = isUrlBarExpanded) {
        isUrlBarExpanded = false
    }
    BackHandler(enabled = !isUrlBarExpanded && uiState.showTabOverview) {
        viewModel.closeTabOverview()
    }
    BackHandler(enabled = !isUrlBarExpanded && !uiState.showTabOverview && activeTab?.canGoBack == true) {
        viewModel.goBack()
    }
    BackHandler(enabled = uiState.findInPage != null) {
        keyboardController?.hide()
        viewModel.closeFindInPage()
    }

    val findFocusRequester = remember { FocusRequester() }
    LaunchedEffect(uiState.findInPage?.tabId) {
        if (uiState.findInPage != null) {
            delay(100)
            findFocusRequester.requestFocus()
            keyboardController?.show()
        }
    }

    LaunchedEffect(activeTab?.url) {
        viewModel.syncUrlInput(activeTab?.url?.takeUnless { it == "about:blank" }.orEmpty())
    }

    LaunchedEffect(homeRequest) {
        if (homeRequest > 0L) {
            isUrlBarExpanded = false
            viewModel.closeTabOverview()
            viewModel.navigate("about:blank")
            viewModel.syncUrlInput("")
            onHomeRequestHandled()
        }
    }
    LaunchedEffect(searchRequest) {
        if (searchRequest > 0L) {
            val currentUrl = activeTab?.url?.takeUnless { it == "about:blank" }.orEmpty()
            isUrlBarExpanded = true
            viewModel.closeTabOverview()
            viewModel.onUrlInputChanged(currentUrl)
            onSearchRequestHandled()
        }
    }
    LaunchedEffect(tabsRequest) {
        if (tabsRequest > 0L) {
            viewModel.openTabOverview()
            onTabsRequestHandled()
        }
    }
    LaunchedEffect(isUrlBarExpanded) {
        if (isUrlBarExpanded) {
            delay(100)
            urlFocusRequester.requestFocus()
            keyboardController?.show()
        }
    }

    // TextFieldValue lets us control the cursor/selection.
    // When the URL bar expands, select-all so the user can type immediately
    // without the old URL getting in the way (and so ADB input text replaces it).
    var urlFieldValue by remember { mutableStateOf(TextFieldValue("")) }
    LaunchedEffect(uiState.urlInput) {
        // Sync string state → TextFieldValue without disturbing an active selection
        if (urlFieldValue.text != uiState.urlInput) {
            urlFieldValue = TextFieldValue(uiState.urlInput)
        }
    }
    LaunchedEffect(isUrlBarExpanded) {
        if (isUrlBarExpanded) {
            // Select-all when bar opens so typing replaces the current URL
            val text = uiState.urlInput.takeUnless { it == "about:blank" }.orEmpty()
            urlFieldValue = TextFieldValue(text, selection = TextRange(0, text.length))
        }
    }

    // Navigate to a URL passed in from an external intent (e.g. adb shell am start -d "https://...")
    LaunchedEffect(initialNavigateUrl) {
        if (!initialNavigateUrl.isNullOrBlank()) {
            viewModel.navigate(initialNavigateUrl)
        }
    }

    // Magnet download feedback snackbar
    val magnetSnackbarHostState = remember { SnackbarHostState() }
    LaunchedEffect(uiState.magnetQueued, uiState.magnetError) {
        val queued = uiState.magnetQueued
        val error = uiState.magnetError
        when {
            queued != null -> {
                val result = magnetSnackbarHostState.showSnackbar(
                    message = "Magnet download added",
                    actionLabel = "Downloads",
                    duration = SnackbarDuration.Short,
                )
                if (result == SnackbarResult.ActionPerformed) {
                    onNavigateToDownloads()
                }
                viewModel.clearMagnetState()
            }
            error != null -> {
                magnetSnackbarHostState.showSnackbar(
                    message = error,
                    duration = SnackbarDuration.Short,
                )
                viewModel.clearMagnetState()
            }
        }
    }

    val onNavigate = {
        val intent = viewModel.submitSearch(urlFieldValue.text)
        if (intent !is SearchIntent.LocalSearch && intent != SearchIntent.Empty) {
            isUrlBarExpanded = false
        }
    }
    val browserAccentColor = BrowserTheme.colorScheme.primary

    Scaffold(
        snackbarHost = { SnackbarHost(magnetSnackbarHostState) },
        topBar = {
            if (!uiState.compactMode) {
                Column {
                    if (!isUrlBarExpanded && uiState.tabs.size > 1) {
                        BrowserTabStrip(
                            tabs = uiState.tabs,
                            activeTabId = uiState.activeTabId,
                            browserAccentColor = browserAccentColor,
                            onSelectTab = { viewModel.selectTab(it) },
                            onCloseTab = { viewModel.closeTab(it) },
                            onNewTab = { viewModel.newTabInCurrentSpace() },
                        )
                    }

                Surface(
                    color = BrowserTheme.colorScheme.surface,
                    border = BorderStroke(0.5.dp, BrowserTheme.colorScheme.outlineVariant),
                    modifier = Modifier.windowInsetsPadding(WindowInsets.statusBars),
                    tonalElevation = 0.dp,
                ) {
                    if (isUrlBarExpanded) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 8.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            IconButton(
                                onClick = { isUrlBarExpanded = false },
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Close search")
                            }

                            OutlinedTextField(
                                value = urlFieldValue,
                                onValueChange = { tfv ->
                                    urlFieldValue = tfv
                                    viewModel.onUrlInputChanged(tfv.text)
                                },
                                singleLine = true,
                                placeholder = { Text("Search or type URL") },
                                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
                                keyboardActions = KeyboardActions(onGo = {
                                    isUrlBarExpanded = false
                                    onNavigate()
                                }),
                                leadingIcon = {
                                    Surface(
                                        onClick = { viewModel.openSearchEngineSelector() },
                                        shape = BrowserTheme.shapes.large,
                                        color = BrowserTheme.colorScheme.surfaceVariant,
                                        border = BorderStroke(0.5.dp, BrowserTheme.colorScheme.outlineVariant),
                                        modifier = Modifier
                                            .padding(start = 8.dp)
                                            .heightIn(min = 48.dp),
                                    ) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                                        ) {
                                            SearchEngineIcon(
                                                engine = uiState.selectedSearchEngine,
                                                size = 20.dp,
                                            )
                                            Spacer(Modifier.width(2.dp))
                                            Icon(
                                                Icons.Default.ArrowDropDown,
                                                contentDescription = "Select engine",
                                                modifier = Modifier.size(16.dp),
                                                tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                            )
                                        }
                                    }
                                },
                                trailingIcon = {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        if (urlFieldValue.text.isNotEmpty()) {
                                            IconButton(
                                                onClick = {
                                                    urlFieldValue = TextFieldValue("")
                                                    viewModel.onUrlInputChanged("")
                                                },
                                                modifier = Modifier.size(48.dp),
                                            ) {
                                                Icon(Icons.Default.Clear, "Clear text", modifier = Modifier.size(18.dp))
                                            }
                                        }
                                        IconButton(
                                            onClick = {
                                                isUrlBarExpanded = false
                                                onNavigate()
                                            },
                                            modifier = Modifier.size(48.dp),
                                        ) {
                                            Icon(
                                                Icons.AutoMirrored.Filled.ArrowForward,
                                                "Navigate",
                                                tint = BrowserTheme.colorScheme.primary,
                                            )
                                        }
                                    }
                                },
                                shape = BrowserTheme.shapes.large,
                                colors = browserOutlinedTextFieldColors(
                                    focusedBorderColor = BrowserTheme.colorScheme.primary,
                                    unfocusedBorderColor = BrowserTheme.colorScheme.outlineVariant,
                                ),
                                modifier = Modifier
                                    .weight(1f)
                                    .focusRequester(urlFocusRequester),
                            )
                        }
                    } else {
                        val url = uiState.activeTab?.url.orEmpty()
                        val isBlank = url == "about:blank" || url.isBlank()
                        val isHttps = url.startsWith("https://")
                        val isInternalPage = url.startsWith("about:")
                        val displayAddress = if (isBlank) {
                            "Search"
                        } else {
                            try {
                                java.net.URI(url).let { uri ->
                                    buildString {
                                        append(uri.host ?: url.removePrefix("https://").removePrefix("http://").substringBefore("/"))
                                        uri.rawPath
                                            ?.takeIf { it.isNotBlank() && it != "/" }
                                            ?.let(::append)
                                    }
                                }
                            } catch (_: Exception) {
                                url.removePrefix("https://").removePrefix("http://").substringBefore("/")
                            }
                        }

                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 8.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            // Site security / tracker icon
                            IconButton(
                                onClick = {
                                    when {
                                        isBlank -> viewModel.openSearchEngineSelector()
                                        isInternalPage -> Unit
                                        else -> viewModel.openTrackerDetails()
                                    }
                                },
                                enabled = !isInternalPage,
                                modifier = Modifier
                                    .size(48.dp)
                                    .semantics {
                                        contentDescription = if (isBlank) {
                                            "Select search engine"
                                        } else if (isHttps) {
                                            "Site security and privacy, secure HTTPS connection"
                                        } else {
                                            "Site security and privacy, not secure HTTP connection"
                                        }
                                    },
                            ) {
                                if (isBlank) {
                                    SearchEngineIcon(
                                        engine = uiState.selectedSearchEngine,
                                        size = 20.dp,
                                    )
                                } else if (isInternalPage) {
                                    Icon(
                                        Icons.Default.Info,
                                        contentDescription = null,
                                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(18.dp),
                                    )
                                } else if (isHttps) {
                                    Icon(
                                        Icons.Default.Lock,
                                        contentDescription = null,
                                        tint = BrowserTheme.colorScheme.tertiary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                } else {
                                    Icon(
                                        Icons.Default.Warning,
                                        contentDescription = null,
                                        tint = BrowserTheme.colorScheme.error,
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                            }

                            Surface(
                                onClick = {
                                    isUrlBarExpanded = true
                                    viewModel.onUrlInputChanged(
                                        url.takeUnless { it == "about:blank" }.orEmpty(),
                                    )
                                },
                                shape = BrowserTheme.shapes.extraLarge,
                                color = BrowserTheme.colorScheme.surfaceContainerLow,
                                border = BorderStroke(
                                    1.dp,
                                    BrowserTheme.colorScheme.outlineVariant.copy(alpha = 0.72f),
                                ),
                                modifier = Modifier
                                    .weight(1f)
                                    .heightIn(min = 48.dp)
                                    .semantics {
                                        contentDescription = "Address bar, $displayAddress"
                                    },
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    modifier = Modifier.padding(horizontal = 12.dp),
                                ) {
                                    if (isBlank) {
                                        Icon(
                                            Icons.Default.Search,
                                            contentDescription = null,
                                            modifier = Modifier.size(16.dp),
                                            tint = BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
                                        )
                                        Text(
                                            displayAddress,
                                            style = BrowserTheme.typography.bodyMedium,
                                            color = BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f),
                                            modifier = Modifier.padding(start = 8.dp),
                                        )
                                    } else {
                                        Text(
                                            displayAddress,
                                            style = BrowserTheme.typography.titleSmall,
                                            color = BrowserTheme.colorScheme.onSurface,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f),
                                        )
                                        if (uiState.activeTabBlockedRequests > 0) {
                                            Spacer(Modifier.width(6.dp))
                                            Surface(
                                                shape = BrowserTheme.shapes.extraSmall,
                                                color = BrowserTheme.colorScheme.primaryContainer,
                                                modifier = Modifier.padding(vertical = 2.dp),
                                            ) {
                                                Text(
                                                    text = "${uiState.activeTabBlockedRequests} blocked",
                                                    style = BrowserTheme.typography.labelSmall,
                                                    color = BrowserTheme.colorScheme.onPrimaryContainer,
                                                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                                                )
                                            }
                                        }
                                    }
                                }
                            }

                            // Reload / Stop button
                            val isLoading = activeTab?.isLoading == true
                            IconButton(
                                onClick = {
                                    if (isLoading) viewModel.stopLoading() else viewModel.reload()
                                },
                                modifier = Modifier.size(48.dp),
                            ) {
                                if (isLoading) {
                                    Icon(
                                        Icons.Default.Close,
                                        contentDescription = "Stop loading",
                                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(20.dp),
                                    )
                                } else {
                                    Icon(
                                        Icons.Default.Refresh,
                                        contentDescription = "Reload",
                                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                            }

                            // Quick Bookmark star button
                            val isBookmarked = uiState.isCurrentPageBookmarked
                            val canBookmark = activeTab?.let { tab ->
                                (tab.url.startsWith("http://") || tab.url.startsWith("https://")) && !tab.isLoading
                            } == true
                            IconButton(
                                onClick = { viewModel.toggleBookmark() },
                                enabled = canBookmark,
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(
                                    if (isBookmarked) Icons.Default.Star else Icons.Default.StarOutline,
                                    contentDescription = if (isBookmarked) "Bookmarked" else "Bookmark",
                                    tint = if (isBookmarked) browserAccentColor
                                           else BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = if (canBookmark) 1f else 0.4f),
                                    modifier = Modifier.size(20.dp),
                                )
                            }

                            // Desktop mode toggle button
                            val isDesktopSite = activeTab?.desktopSiteEnabled == true
                            val canToggleDesktop = activeTab?.let { tab ->
                                tab.url.startsWith("http://") || tab.url.startsWith("https://")
                            } == true
                            IconButton(
                                onClick = { viewModel.toggleDesktopSite() },
                                enabled = canToggleDesktop,
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(
                                    Icons.Default.DesktopWindows,
                                    contentDescription = if (isDesktopSite) "Desktop site on" else "Desktop site off",
                                    tint = if (isDesktopSite) browserAccentColor
                                           else BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = if (canToggleDesktop) 1f else 0.4f),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                    }
                }

                if (uiState.activeTab?.isLoading == true) {
                    val currentProgress = (uiState.activeTab?.progress ?: 0) / 100f
                    if (currentProgress > 0.05f) {
                        LinearProgressIndicator(
                            progress = { currentProgress },
                            modifier = Modifier.fillMaxWidth().height(2.5.dp),
                            color = browserAccentColor,
                        )
                    } else {
                        LinearProgressIndicator(
                            modifier = Modifier.fillMaxWidth().height(2.5.dp),
                            color = browserAccentColor,
                        )
                    }
                }

                if (
                    isUrlBarExpanded &&
                    (
                        uiState.searchSuggestions.isNotEmpty() ||
                            uiState.isLoadingSearchSuggestions ||
                            uiState.searchSuggestionError != null ||
                            uiState.showLocalSearchEmpty
                        )
                ) {
                    Surface(
                        tonalElevation = 6.dp,
                        shape = BrowserTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(max = 320.dp)
                                .verticalScroll(rememberScrollState())
                                .padding(vertical = 4.dp),
                        ) {
                            if (uiState.isLoadingSearchSuggestions) {
                                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                            }
                            uiState.searchSuggestionError?.let { error ->
                                Text(
                                    text = error,
                                    color = BrowserTheme.colorScheme.error,
                                    style = BrowserTheme.typography.bodySmall,
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                                )
                            }
                            if (uiState.showLocalSearchEmpty) {
                                Text(
                                    text = "No matching bookmarks, history, or open tabs",
                                    style = BrowserTheme.typography.bodySmall,
                                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                                )
                            }
                            uiState.searchSuggestions.take(5).forEach { suggestion ->
                                val icon = when {
                                    suggestion.category.contains("bookmark", ignoreCase = true) -> Icons.Default.Star
                                    suggestion.category.contains("history", ignoreCase = true) -> Icons.Default.History
                                    suggestion.category.contains("tab", ignoreCase = true) -> Icons.Default.GridView
                                    else -> Icons.Default.Search
                                }
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable(role = Role.Button) {
                                            viewModel.applySuggestion(suggestion)
                                            isUrlBarExpanded = false
                                        }
                                        .padding(horizontal = 16.dp, vertical = 8.dp),
                                ) {
                                    Icon(
                                        icon,
                                        null,
                                        tint = BrowserTheme.colorScheme.primary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Column(modifier = Modifier.weight(1f).padding(start = 12.dp)) {
                                        Text(
                                            suggestion.title,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            style = BrowserTheme.typography.bodyMedium,
                                        )
                                        Text(
                                            suggestion.category,
                                            style = BrowserTheme.typography.labelSmall,
                                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                    IconButton(
                                        onClick = {
                                            urlFieldValue = TextFieldValue(
                                                suggestion.title,
                                                selection = TextRange(suggestion.title.length),
                                            )
                                            viewModel.onUrlInputChanged(suggestion.title)
                                        },
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            Icons.Default.NorthWest,
                                            contentDescription = "Complete query",
                                            modifier = Modifier.size(16.dp),
                                            tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
                }
            }
        },
        bottomBar = {
            if (!isUrlBarExpanded && !uiState.compactMode) {

                BrowserBottomBar(
                    canGoBack = activeTab?.canGoBack == true,
                    tabCount = uiState.tabs.size,
                    ongoingDownloadCount = ongoingDownloadCount,
                    onBack = { viewModel.goBack() },
                    onHome = {
                        viewModel.navigate("about:blank")
                        viewModel.syncUrlInput("")
                    },
                    onDownloads = onNavigateToDownloads,
                    onTabs = { viewModel.openTabOverview() },
                    onMenu = openMenu,
                )
            }
        },
    ) { innerPadding ->
        Box(modifier = Modifier.padding(innerPadding).fillMaxSize()) {
            // Observe the active tab's CloudflareBypassController StateFlow and push to ViewModel
            LaunchedEffect(uiState.activeTabId) {
                val controller = viewModel.activeCfController() ?: return@LaunchedEffect
                controller.state.collect { state ->
                    viewModel.onCfBypassStateChanged(state)
                }
            }

            // Error banner
            uiState.activeTab?.errorText?.let { error ->
                Surface(
                    color = BrowserTheme.colorScheme.errorContainer,
                    modifier = Modifier.fillMaxWidth().align(Alignment.TopCenter),
                ) {
                    Text(
                        text = error,
                        color = BrowserTheme.colorScheme.onErrorContainer,
                        style = BrowserTheme.typography.bodySmall,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                }
            }

            // Cloudflare bypass banner — shown above all content while a challenge is active
            val cfState = uiState.cloudflareBypassState
            AnimatedVisibility(
                visible = cfState is CloudflareBypassState.Bypassing || cfState is CloudflareBypassState.Failed,
                enter = slideInVertically { -it },
                exit = slideOutVertically { -it },
                modifier = Modifier.align(Alignment.TopCenter).zIndex(10f),
            ) {
                Surface(
                    color = if (cfState is CloudflareBypassState.Failed)
                        BrowserTheme.colorScheme.errorContainer
                    else
                        BrowserTheme.colorScheme.tertiaryContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (cfState is CloudflareBypassState.Bypassing) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(18.dp),
                                strokeWidth = 2.dp,
                                color = BrowserTheme.colorScheme.onTertiaryContainer,
                            )
                        } else {
                            Icon(
                                Icons.Default.Shield,
                                contentDescription = null,
                                tint = BrowserTheme.colorScheme.error,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                        Text(
                            text = when (cfState) {
                                is CloudflareBypassState.Bypassing ->
                                    "Bypassing ${cfState.provider.displayName} security check\u2026"
                                is CloudflareBypassState.Failed ->
                                    "${cfState.provider.displayName} bypass failed: ${cfState.reason}"
                                else -> ""
                            },
                            style = BrowserTheme.typography.bodySmall,
                            color = if (cfState is CloudflareBypassState.Failed)
                                BrowserTheme.colorScheme.onErrorContainer
                            else
                                BrowserTheme.colorScheme.onTertiaryContainer,
                            modifier = Modifier.weight(1f),
                        )
                        if (cfState is CloudflareBypassState.Failed) {
                            TextButton(onClick = { viewModel.resetCloudflareBypass() }) {
                                Text("Dismiss")
                            }
                        }
                    }
                }
            }

            if (isMenuVisible) {
                BrowserMenuSheet(
                    activeTab = activeTab,
                    uiState = uiState,
                    browserAccentColor = browserAccentColor,
                    onDismiss = closeMenu,
                    onNavigateHome = {
                        closeMenu()
                        viewModel.navigate("about:blank")
                        viewModel.syncUrlInput("")
                    },
                    onGoBack = {
                        closeMenu()
                        viewModel.goBack()
                    },
                    onGoForward = {
                        closeMenu()
                        viewModel.goForward()
                    },
                    onReload = {
                        closeMenu()
                        if (activeTab?.isLoading == true) viewModel.stopLoading()
                        else viewModel.reload()
                    },
                    onToggleBookmark = {
                        closeMenu()
                        viewModel.toggleBookmark()
                    },
                    onDownloadMedia = {
                        val tab = activeTab
                        if (tab != null) {
                            closeMenu()
                            onDownloadCurrentPage(tab.url, tab.title.orEmpty())
                        }
                    },
                    onNewTab = {
                        closeMenu()
                        viewModel.newTabInCurrentSpace()
                    },
                    onOpenTabs = {
                        closeMenu()
                        viewModel.openTabOverview()
                    },
                    onFindInPage = {
                        closeMenu()
                        isUrlBarExpanded = false
                        keyboardController?.hide()
                        viewModel.closeTabOverview()
                        if (!viewModel.openFindInPage()) {
                            Toast.makeText(context, "No active page to search.", Toast.LENGTH_SHORT).show()
                        }
                    },
                    onSharePage = {
                        closeMenu()
                        viewModel.shareCurrentPage()
                    },
                    onCopyUrl = {
                        closeMenu()
                        viewModel.copyCurrentPageUrl()
                    },
                    onOpenExternally = {
                        closeMenu()
                        viewModel.openCurrentPageExternally()
                    },
                    onToggleDesktopSite = {
                        closeMenu()
                        viewModel.toggleDesktopSite()
                    },
                    onOpenTrackerDetails = {
                        closeMenu()
                        viewModel.openTrackerDetails()
                    },
                    onOpenAdBlockingSettings = {
                        closeMenu()
                        viewModel.openAdBlockingSettings()
                    },
                    onOpenPrivacySettings = {
                        closeMenu()
                        viewModel.openPrivacySettings()
                    },
                    onOpenBookmarks = {
                        closeMenu()
                        viewModel.openBookmarks()
                    },
                    onOpenHistory = {
                        closeMenu()
                        viewModel.openHistory()
                    },
                    onOpenDownloads = {
                        closeMenu()
                        onNavigateToDownloads()
                    },
                    onOpenExtensions = {
                        closeMenu()
                        viewModel.openExtensions()
                    },
                    onOpenFetchxRemote = {
                        closeMenu()
                        if (!viewModel.clickFetchxRemoteAction()) {
                            Toast.makeText(
                                context,
                                "FetchX Remote extension is not ready",
                                Toast.LENGTH_SHORT,
                            ).show()
                        }
                    },
                    onOpenSpaces = {
                        closeMenu()
                        viewModel.openSpaceSwitcher()
                    },
                    onOpenThemePicker = {
                        closeMenu()
                        viewModel.openThemePicker()
                    },
                    onToggleCompactMode = {
                        closeMenu()
                        viewModel.toggleCompactMode()
                    },
                    onOpenSettings = {
                        closeMenu()
                        viewModel.openBrowserSettings()
                    },
                    onOpenStorage = {
                        closeMenu()
                        onOpenStorage()
                    },
                    onOpenUpdates = {
                        closeMenu()
                        showBrowserUpdates = true
                    },
                )
            }

            // GeckoView
            AndroidView(
                factory = { ctx ->
                    GeckoView(ctx).also { viewModel.attachView(it, GeckoRuntimeHolder.getOrCreate(ctx)) }
                },
                onRelease = { view ->
                    view.releaseSession()
                },
                modifier = Modifier.fillMaxSize(),
            )

            if (uiState.isRestoringTabs) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(BrowserTheme.colorScheme.background)
                        .clickable {},
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator()
                }
            }

            // Floating pill to exit compact mode
            if (uiState.compactMode) {
                Surface(
                    onClick = { viewModel.toggleCompactMode() },
                    shape = CircleShape,
                    color = BrowserTheme.colorScheme.primaryContainer,
                    border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = 28.dp)
                        .size(48.dp),
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            Icons.Default.Fullscreen,
                            contentDescription = "Exit compact mode",
                            tint = BrowserTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
            }


            // ── Essentials / new-tab page (Feature 3) ─────────────────────────
            if (uiState.showEssentials) {
                EssentialsPage(
                    recentEntries = uiState.essentials,
                    ongoingDownloadCount = ongoingDownloadCount,
                    selectedSearchEngine = uiState.selectedSearchEngine,
                    profileName = uiState.selectedProfile?.name ?: "Default",
                    profileAccentColor = browserAccentColor,
                    onSearch = {
                        isUrlBarExpanded = true
                        viewModel.onUrlInputChanged("")
                    },
                    onNavigateRecent = { viewModel.navigateToEssential(it) },
                    onOpenBookmarks = { viewModel.openBookmarks() },
                    onOpenHistory = { viewModel.openHistory() },
                    onOpenDownloads = onNavigateToDownloads,
                    modifier = Modifier.fillMaxSize(),
                )
            }

            uiState.findInPage?.let { findState ->
                FindInPagePanel(
                    state = findState,
                    focusRequester = findFocusRequester,
                    onQueryChange = viewModel::updateFindQuery,
                    onPrevious = viewModel::findPreviousMatch,
                    onNext = viewModel::findNextMatch,
                    onClear = { viewModel.updateFindQuery("") },
                    onClose = {
                        keyboardController?.hide()
                        viewModel.closeFindInPage()
                    },
                )
            }

            if (!isDownloadStatusDismissed) downloadStatusItems.firstOrNull()?.let { item ->
                BrowserDownloadStatus(
                    item = item,
                    onClick = onNavigateToDownloads,
                    onDismiss = { isDownloadStatusDismissed = true },
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(
                            horizontal = 16.dp,
                            vertical = 12.dp,
                        )
                        .padding(
                            bottom = if (uiState.showVideoDownloadBar && uiState.detectedVideos.isNotEmpty()) {
                                88.dp
                            } else {
                                0.dp
                            },
                        ),
                )
            }

            // ── Video detected pill (tap to open picker) ──────────────────────
            AnimatedVisibility(
                visible = uiState.showVideoDownloadBar && uiState.detectedVideos.isNotEmpty(),
                enter = slideInVertically(initialOffsetY = { it }),
                exit = slideOutVertically(targetOffsetY = { it }),
                modifier = Modifier.align(Alignment.BottomCenter),
            ) {
                var showPicker by remember { mutableStateOf(false) }
                val count = uiState.detectedVideos.size
                val detectedQualities = uiState.detectedVideos
                    .mapNotNull { VideoInterceptor.extractQuality(it.url) ?: VideoInterceptor.extractQuality(it.suggestedFilename) }
                    .distinct()
                val qualitySummary = detectedQualities.joinToString(", ")

                Surface(
                    tonalElevation = 6.dp,
                    shape = BrowserTheme.shapes.large,
                    color = BrowserTheme.colorScheme.secondaryContainer,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .clickable { showPicker = true }
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                    ) {
                        Icon(
                            Icons.Default.Download,
                            contentDescription = null,
                            tint = BrowserTheme.colorScheme.onSecondaryContainer,
                            modifier = Modifier.size(20.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            if (qualitySummary.isNotEmpty()) {
                                "$count videos detected ($qualitySummary) — tap to choose quality"
                            } else {
                                "$count videos detected — tap to view quality options"
                            },
                            style = BrowserTheme.typography.bodySmall,
                            color = BrowserTheme.colorScheme.onSecondaryContainer,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(8.dp))
                        IconButton(
                            onClick = viewModel::dismissVideoBar,
                            modifier = Modifier.size(48.dp),
                        ) {
                            Icon(
                                Icons.Default.Close,
                                "Dismiss",
                                modifier = Modifier.size(16.dp),
                                tint = BrowserTheme.colorScheme.onSecondaryContainer,
                            )
                        }
                    }
                }

                // ── Video picker bottom sheet ──────────────────────────────────
                if (showPicker) {
                    ModalBottomSheet(onDismissRequest = { showPicker = false }) {
                        LazyColumn(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(max = 400.dp),
                            contentPadding = PaddingValues(bottom = 32.dp),
                        ) {
                            item {
                                Text(
                                    "Choose video source",
                                    style = BrowserTheme.typography.titleMedium,
                                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                                )
                                HorizontalDivider()
                            }
                            items(uiState.detectedVideos) { video ->
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable {
                                            showPicker = false
                                            if (isDirectMediaUrl(video.url)) {
                                                viewModel.downloadDetectedVideo(video)
                                            } else {
                                                viewModel.requestMediaFormats(video)
                                            }
                                        }
                                        .padding(horizontal = 16.dp, vertical = 12.dp),
                                ) {
                                    Icon(
                                        Icons.Default.OndemandVideo,
                                        contentDescription = null,
                                        tint = BrowserTheme.colorScheme.primary,
                                        modifier = Modifier.size(24.dp),
                                    )
                                    Spacer(Modifier.width(12.dp))
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            VideoInterceptor.extractQuality(video.url)
                                                ?: VideoInterceptor.extractQuality(video.suggestedFilename)
                                                ?: video.suggestedFilename,
                                            style = BrowserTheme.typography.bodyMedium,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            video.mimeType?.substringBefore(";") ?: video.url.let {
                                                val path = it.substringBefore("?").substringBefore("#").trimEnd('/')
                                                val ext = path.substringAfterLast(".", "")
                                                if (ext.isNotEmpty()) ext.uppercase() else "Video"
                                            },
                                            style = BrowserTheme.typography.labelSmall,
                                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                                        )
                                        Text(
                                            video.url.substringBefore("?").take(60),
                                            style = BrowserTheme.typography.labelSmall,
                                            color = BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Spacer(Modifier.width(4.dp))
                                    IconButton(
                                        onClick = {
                                            if (isHttpOrHttpsPageUrl(video.url)) {
                                                showPicker = false
                                                viewModel.navigate(video.url)
                                            } else {
                                                Toast.makeText(
                                                    context,
                                                    "This video URL cannot be opened in FetchX",
                                                    Toast.LENGTH_LONG,
                                                ).show()
                                            }
                                        },
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            Icons.Default.PlayArrow,
                                            contentDescription = "Play",
                                            tint = BrowserTheme.colorScheme.primary,
                                            modifier = Modifier.size(20.dp),
                                        )
                                    }
                                    IconButton(
                                        onClick = {
                                            showPicker = false
                                            if (isDirectMediaUrl(video.url)) {
                                                viewModel.downloadDetectedVideo(video)
                                            } else {
                                                viewModel.requestMediaFormats(video)
                                            }
                                        },
                                        modifier = Modifier.size(48.dp),
                                    ) {
                                        Icon(
                                            Icons.Default.Download,
                                            contentDescription = "Download",
                                            tint = BrowserTheme.colorScheme.primary,
                                            modifier = Modifier.size(20.dp),
                                        )
                                    }
                                }
                                HorizontalDivider(modifier = Modifier.padding(start = 52.dp))
                            }
                        }
                    }
                }
            }
        }
    }

    uiState.pendingMediaVideo?.let { video ->
        val formatPickerButtonColors = ButtonDefaults.textButtonColors(
            contentColor = BrowserTheme.colorScheme.onSurface,
        )
        AlertDialog(
            onDismissRequest = viewModel::closeMediaFormatPicker,
            title = { Text("Choose video format") },
            text = {
                when {
                    uiState.isDiscoveringMediaFormats -> Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(20.dp),
                            strokeWidth = 2.dp,
                        )
                        Text("Finding available qualities and audio formats…")
                    }
                    uiState.mediaFormatError != null -> Column {
                        Text(uiState.mediaFormatError.orEmpty())
                        uiState.mediaQueueError?.let { error ->
                            Text(
                                error,
                                color = BrowserTheme.colorScheme.error,
                                modifier = Modifier.padding(top = 8.dp),
                            )
                        }
                        TextButton(
                            onClick = { viewModel.requestMediaFormats(video) },
                            enabled = !uiState.isQueueingMedia,
                            colors = formatPickerButtonColors,
                        ) {
                            Text("Retry")
                        }

                        if (uiState.mediaFormats.isEmpty()) {
                            TextButton(
                                onClick = { viewModel.downloadDetectedVideo(video) },
                                enabled = !uiState.isQueueingMedia,
                                colors = formatPickerButtonColors,
                            ) {
                                Text(if (uiState.isQueueingMedia) "Adding download…" else "Download automatically")
                            }
                        }
                    }
                    else -> {
                        val otherStreams = uiState.detectedVideos
                            .filter { it.suggestedFilename != video.suggestedFilename || it.url != video.url }

                        LazyColumn(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(max = 320.dp),
                            contentPadding = PaddingValues(bottom = 8.dp),
                        ) {
                            item {
                                uiState.mediaQueueError?.let { error ->
                                    Text(error, color = BrowserTheme.colorScheme.error)
                                }
                                TextButton(
                                    onClick = { viewModel.downloadDetectedVideo(video) },
                                    enabled = !uiState.isQueueingMedia,
                                    modifier = Modifier.fillMaxWidth(),
                                    colors = formatPickerButtonColors,
                                ) {
                                    Text(
                                        if (uiState.isQueueingMedia) {
                                            "Adding download…"
                                        } else {
                                            "Automatic best quality"
                                        },
                                    )
                                }
                                Text(
                                    "Extract audio",
                                    style = BrowserTheme.typography.labelMedium,
                                    modifier = Modifier.padding(top = 8.dp, bottom = 2.dp),
                                )
                            }
                            items(listOf("mp3" to "MP3 audio", "m4a" to "M4A audio")) { (format, label) ->
                                TextButton(
                                    onClick = {
                                        viewModel.downloadDetectedVideo(
                                            video = video,
                                            formatLabel = label,
                                            audioFormat = format,
                                        )
                                    },
                                    modifier = Modifier.fillMaxWidth(),
                                    enabled = !uiState.isQueueingMedia,
                                    colors = formatPickerButtonColors,
                                ) {
                                    Text(label)
                                }
                            }

                            items(uiState.mediaFormats) { format ->
                                TextButton(
                                    onClick = {
                                        viewModel.downloadDetectedVideo(
                                            video,
                                            format.formatId,
                                            format.extension,
                                            format.label,
                                            format.title,
                                            format.platform,
                                        )
                                    },
                                    modifier = Modifier.fillMaxWidth(),
                                    enabled = !uiState.isQueueingMedia,
                                    colors = formatPickerButtonColors,
                                ) {
                                    Text(
                                        format.label,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }

                            if (otherStreams.isNotEmpty()) {
                                item {
                                    Text(
                                        "Other detected streams:",
                                        style = BrowserTheme.typography.labelMedium,
                                        modifier = Modifier.padding(top = 8.dp, bottom = 4.dp),
                                    )
                                }
                                items(otherStreams) { stream ->
                                    TextButton(
                                        onClick = { viewModel.downloadDetectedVideo(stream) },
                                        modifier = Modifier.fillMaxWidth(),
                                        colors = formatPickerButtonColors,
                                    ) {
                                        Text(
                                            stream.suggestedFilename,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                            } else if (uiState.mediaFormats.isEmpty()) {
                                item {
                                    Text(
                                        "No selectable formats were found. Automatic quality selection is still available.",
                                        style = BrowserTheme.typography.bodySmall,
                                        modifier = Modifier.padding(top = 8.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(
                    onClick = viewModel::closeMediaFormatPicker,
                    colors = formatPickerButtonColors,
                ) {
                    Text("Cancel")
                }
            },
        )
    }

    uiState.pendingDownloads.firstOrNull()?.let { download ->
        ModalBottomSheet(
            onDismissRequest = viewModel::clearPendingDownload,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 24.dp)
                    .padding(bottom = 24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Download with FetchX?", style = BrowserTheme.typography.titleLarge)
                Text(
                    text = download.filename?.takeIf(String::isNotBlank) ?: "Unknown filename",
                    style = BrowserTheme.typography.titleMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                browserDownloadMetadataLabel(
                    filename = download.filename,
                    mimeType = download.mimeType,
                    contentLength = download.contentLength,
                )?.let { metadata ->
                    Text(
                        text = metadata,
                        style = BrowserTheme.typography.bodyMedium,
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Surface(
                    shape = BrowserTheme.shapes.medium,
                    color = BrowserTheme.colorScheme.surfaceContainerHighest,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            "Save to",
                            style = BrowserTheme.typography.labelMedium,
                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                        Text(
                            "FetchX app storage",
                            style = BrowserTheme.typography.bodyMedium,
                        )
                    }
                }
                Text(
                    "If you cancel, the browser cannot continue this response.",
                    style = BrowserTheme.typography.bodySmall,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TextButton(onClick = viewModel::clearPendingDownload) {
                        Text("Cancel")
                    }
                    TextButton(
                        onClick = {
                            viewModel.clearPendingDownload()
                            coroutineScope.launch {
                                try {
                                    onInterceptBrowserDownload(download.url, download.filename)
                                    val result = magnetSnackbarHostState.showSnackbar(
                                        message = "Download started",
                                        actionLabel = "Downloads",
                                        duration = SnackbarDuration.Short,
                                    )
                                    if (result == SnackbarResult.ActionPerformed) {
                                        onNavigateToDownloads()
                                    }
                                } catch (cancelled: CancellationException) {
                                    throw cancelled
                                } catch (error: Exception) {
                                    magnetSnackbarHostState.showSnackbar(
                                        message = error.message ?: "Could not start download",
                                        duration = SnackbarDuration.Long,
                                    )
                                }
                            }
                        },
                    ) {
                        Text("Download")
                    }
                }
            }
        }
    }

    // â”€â”€ Dialogs â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€

    if (uiState.showHistory) {
        BrowserHistoryScreen(
            entries = uiState.historyEntries,
            onDismiss = viewModel::closeHistory,
            onOpen = viewModel::navigateToHistoryEntry,
            onDelete = viewModel::removeHistoryEntry,
            onClear = viewModel::clearHistory,
        )
    }

    if (uiState.showBookmarks) {
        BrowserBookmarksScreen(
            bookmarks = uiState.bookmarks,
            onDismiss = viewModel::closeBookmarks,
            onOpen = viewModel::navigateToBookmark,
            onEdit = viewModel::updateBookmark,
            onDelete = viewModel::removeBookmark,
        )
    }

    if (uiState.showTrackerDetails) {
        SitePrivacyDialog(
            url = uiState.activeTab?.url.orEmpty(),
            trackerProtectionEnabled = uiState.trackerBlockingEnabled,
            blockedRequests = uiState.activeTabBlockedRequests,
            blockedHosts = uiState.activeTabBlockedHosts,
            onTrackerProtectionChange = viewModel::setTrackerBlockingEnabled,
            onDismiss = viewModel::closeTrackerDetails,
        )
    }

    uiState.sitePermissionPrompt?.let { prompt ->
        SitePermissionPromptDialog(
            prompt = prompt,
            onResolve = { allowed -> viewModel.resolveSitePermissionPrompt(prompt.id, allowed) },
        )
    }

    if (uiState.showPrivacySettings) {
        PrivacySettingsDialog(
            settings = uiState.privacySettings,
            onFingerprintingProtectionChange = viewModel::setFingerprintingProtectionEnabled,
            onCryptominingProtectionChange = viewModel::setCryptominingProtectionEnabled,
            onThirdPartyCookieIsolationChange = viewModel::setThirdPartyCookieIsolationEnabled,
            onHttpsOnlyChange = viewModel::setHttpsOnlyEnabled,
            onDismiss = viewModel::closePrivacySettings,
        )
    }

    if (uiState.showAdBlockingSettings) {
        AdBlockingSettingsDialog(
            settings = uiState.privacySettings,
            extensionManagerState = uiState.extensionManagerState,
            onGeckoTrackingProtectionChange = viewModel::setGeckoTrackingProtectionEnabled,
            onUBlockOriginChange = viewModel::setUBlockOriginEnabled,
            onDismiss = viewModel::closeAdBlockingSettings,
        )
    }

    // â”€â”€ Card-based tab grid (Quick Win #2 + #3 swipe-to-dismiss) â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
    if (uiState.showTabOverview) {
        TabGridSheet(
            tabs = uiState.tabs,
            activeTabId = uiState.activeTabId,
            profiles = uiState.profiles,
            selectedProfileId = uiState.selectedProfileId,
            onSelect = { viewModel.selectTab(it); viewModel.closeTabOverview() },
            onClose = { viewModel.closeTab(it) },
            onCloseAll = { spaceId -> viewModel.closeAllTabs(spaceId) },
            onNewTab = { spaceId -> viewModel.newTab(spaceId = spaceId); viewModel.closeTabOverview() },
            onDismiss = viewModel::closeTabOverview,
            onOpenBrowserMenu = {
                viewModel.closeTabOverview()
                onOpenBrowserMenu()
            },
        )
    }


    if (uiState.showBrowserSettings) {
        BrowserSettingsDialog(
            searchEngine = uiState.selectedSearchEngine,
            searchSuggestionsEnabled = uiState.browserSuggestionsEnabled,
            profileName = uiState.selectedProfile?.name ?: "Default",
            versionName = browserVersionName,
            onSearchSuggestionsChanged = viewModel::setBrowserSuggestionsEnabled,
            onDismiss = viewModel::closeBrowserSettings,
            onOpenSearchEngine = {
                viewModel.closeBrowserSettings()
                viewModel.openSearchEngineSelector()
            },
            onOpenThemePicker = {
                viewModel.closeBrowserSettings()
                viewModel.openThemePicker()
            },
            onOpenAdBlocking = {
                viewModel.closeBrowserSettings()
                viewModel.openAdBlockingSettings()
            },
            onOpenPrivacy = {
                viewModel.closeBrowserSettings()
                viewModel.openPrivacySettings()
            },
            onOpenTrackingProtection = {
                viewModel.closeBrowserSettings()
                viewModel.openTrackerDetails()
            },
            onOpenHistory = {
                viewModel.closeBrowserSettings()
                viewModel.openHistory()
            },
            onOpenTabs = {
                viewModel.closeBrowserSettings()
                viewModel.openTabOverview()
            },
            onOpenSpaces = {
                viewModel.closeBrowserSettings()
                viewModel.openSpaceSwitcher()
            },
            onOpenDownloads = {
                viewModel.closeBrowserSettings()
                onNavigateToDownloads()
            },
            onOpenUpdates = {
                viewModel.closeBrowserSettings()
                showBrowserUpdates = true
            },
        )
    }

    if (showBrowserUpdates) {
        BrowserUpdatesDialog(
            versionName = browserVersionName,
            onDismiss = { showBrowserUpdates = false },
            onCheckForUpdates = {
                showBrowserUpdates = false
                viewModel.navigate("https://github.com/MeherMankar/FetchX/releases/latest")
            },
        )
    }

    // ── Space switcher (Feature 2) ──────────────────────────────────────────
    if (uiState.showSpaceSwitcher) {
        SpaceSwitcherDialog(
            profiles = uiState.profiles,
            selectedProfileId = uiState.selectedProfileId,
            onSelect = { viewModel.switchProfile(it) },
            onDismiss = { viewModel.closeSpaceSwitcher() },
        )
    }

    // ── Theme picker (Feature 4) ────────────────────────────────────────────
    if (uiState.showThemePicker) {
        ThemePickerDialog(
            currentSeed = themeSeedColor,
            onApply = { seed ->
                viewModel.closeThemePicker()
                onThemeColorChange(seed)
            },
            onDismiss = { viewModel.closeThemePicker() },
        )
    }

    // ── Search engine selector ─────────────────────────────────────────────
    if (uiState.showSearchEngineSelector) {
        SearchEngineSelectorDialog(
            current = uiState.selectedSearchEngine,
            onSelect = viewModel::selectSearchEngine,
            onDismiss = viewModel::closeSearchEngineSelector,
        )
    }

    if (uiState.showProfileSwitcher) {
        ProfileSwitcherDialog(
            profiles = uiState.profiles,
            selectedProfileId = uiState.selectedProfileId,
            onSelect = viewModel::switchProfile,
            onDismiss = viewModel::closeProfileSwitcher,
        )
    }

    uiState.fetchxRemotePopupSession?.let { session ->
        FetchxRemotePopupDialog(
            session = session,
            onDismiss = viewModel::closeFetchxRemotePopup,
        )
    }

    if (uiState.showExtensions) {
        ExtensionsDialog(
            state = uiState.extensionManagerState,
            isImporting = uiState.isImportingExtension,
            firefoxAddonsState = uiState.firefoxAddonsCatalogState,
            onDismiss = viewModel::closeExtensions,
            onRefresh = viewModel::refreshExtensions,
            onInstall = { extensionPicker.launch(arrayOf("application/x-xpinstall")) },
            onSearchFirefoxAddons = viewModel::searchFirefoxAddons,
            onInstallFirefoxAddon = viewModel::installFirefoxAddon,
            onEnable = viewModel::enableExtension,
            onDisable = viewModel::disableExtension,
            onRemove = viewModel::removeExtension,
        )
    }
    uiState.extensionManagerState.permissionRequest?.let { request ->
        ExtensionPermissionDialog(
            request = request,
            onResolve = viewModel::resolveExtensionPermissionRequest,
        )
    }
}

@Composable
private fun FetchxRemotePopupDialog(
    session: GeckoSession,
    onDismiss: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth(0.94f)
                .height(440.dp),
            shape = BrowserTheme.shapes.large,
            tonalElevation = 8.dp,
        ) {
            Column {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(48.dp)
                        .padding(start = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "FetchX Remote",
                        style = BrowserTheme.typography.titleMedium,
                        modifier = Modifier.weight(1f),
                    )
                    IconButton(onClick = onDismiss) {
                        Icon(Icons.Default.Close, contentDescription = "Close FetchX Remote")
                    }
                }
                AndroidView(
                    factory = { context -> GeckoView(context).also { it.setSession(session) } },
                    onRelease = { it.releaseSession() },
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun EssentialsPage(
    recentEntries: List<Essential>,
    ongoingDownloadCount: Int,
    selectedSearchEngine: SearchEngine,
    profileName: String,
    profileAccentColor: Color,
    onSearch: () -> Unit,
    onNavigateRecent: (String) -> Unit,
    onOpenBookmarks: () -> Unit,
    onOpenHistory: () -> Unit,
    onOpenDownloads: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    var currentTime by remember { mutableStateOf(Date()) }
    LaunchedEffect(Unit) {
        while (true) {
            val now = Date()
            currentTime = now
            delay(60_000L - (now.time % 60_000L))
        }
    }
    val timeLabel = android.text.format.DateFormat.getTimeFormat(context).format(currentTime)
    val dateLabel = android.text.format.DateFormat.getLongDateFormat(context).format(currentTime)

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(BrowserTheme.colorScheme.background)
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp, vertical = 20.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = "FetchX",
                    style = BrowserTheme.typography.titleMedium,
                    fontWeight = FontWeight.Medium,
                    color = BrowserTheme.colorScheme.onSurface,
                )
                Surface(
                    shape = BrowserTheme.shapes.medium,
                    color = BrowserTheme.colorScheme.surfaceContainerLow,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(8.dp)
                                .background(profileAccentColor, CircleShape),
                        )
                        Text(
                            text = profileName,
                            style = BrowserTheme.typography.labelMedium,
                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                        )
                    }
                }
            }

            Text(
                text = timeLabel,
                style = BrowserTheme.typography.displaySmall,
                fontWeight = FontWeight.Normal,
                color = BrowserTheme.colorScheme.onSurface,
                modifier = Modifier
                    .align(Alignment.CenterHorizontally)
                    .padding(top = 28.dp),
            )
            Text(
                text = dateLabel,
                style = BrowserTheme.typography.bodySmall,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier
                    .align(Alignment.CenterHorizontally)
                    .padding(top = 4.dp, bottom = 20.dp),
            )
            Surface(
                onClick = onSearch,
                shape = BrowserTheme.shapes.extraLarge,
                color = BrowserTheme.colorScheme.surfaceContainerLow,
                border = BorderStroke(
                    1.dp,
                    BrowserTheme.colorScheme.outlineVariant.copy(alpha = 0.72f),
                ),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 56.dp)
                    .semantics {
                        contentDescription = "Search or type URL"
                        role = Role.Button
                    },
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    SearchEngineIcon(engine = selectedSearchEngine, size = 20.dp)
                    Text(
                        text = "Search or type URL",
                        style = BrowserTheme.typography.bodyLarge,
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.weight(1f),
                    )
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowForward,
                        contentDescription = null,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }

            Spacer(Modifier.height(16.dp))
            Surface(
                onClick = onOpenDownloads,
                shape = BrowserTheme.shapes.medium,
                color = BrowserTheme.colorScheme.surfaceContainerLow,
                border = BorderStroke(
                    1.dp,
                    BrowserTheme.colorScheme.outlineVariant.copy(alpha = 0.72f),
                ),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 72.dp)
                    .semantics {
                        contentDescription = if (ongoingDownloadCount > 0) {
                            "Downloads, $ongoingDownloadCount ongoing"
                        } else {
                            "Downloads, no ongoing downloads"
                        }
                        role = Role.Button
                    },
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Surface(
                        shape = BrowserTheme.shapes.medium,
                        color = BrowserTheme.colorScheme.surfaceContainerHigh,
                        modifier = Modifier.size(40.dp),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                Icons.Default.Download,
                                contentDescription = null,
                                tint = BrowserTheme.colorScheme.primary,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Downloads",
                            style = BrowserTheme.typography.titleSmall,
                            color = BrowserTheme.colorScheme.onSurface,
                        )
                        Text(
                            text = when (ongoingDownloadCount) {
                                0 -> "No ongoing downloads"
                                1 -> "1 ongoing download"
                                else -> "$ongoingDownloadCount ongoing downloads"
                            },
                            style = BrowserTheme.typography.bodySmall,
                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowForward,
                        contentDescription = null,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }

            Spacer(Modifier.height(24.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = "Top sites",
                    style = BrowserTheme.typography.titleMedium,
                    color = BrowserTheme.colorScheme.onBackground,
                    modifier = Modifier.weight(1f),
                )
                if (recentEntries.isNotEmpty()) {
                    Text(
                        text = "Most visited",
                        style = BrowserTheme.typography.labelMedium,
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Spacer(Modifier.height(12.dp))
            if (recentEntries.isEmpty()) {
                Text(
                    text = "Sites you visit will appear here",
                    style = BrowserTheme.typography.bodyMedium,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = 20.dp),
                    textAlign = TextAlign.Center,
                )
            } else {
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    maxItemsInEachRow = 4,
                    horizontalArrangement = Arrangement.spacedBy(
                        12.dp,
                        Alignment.CenterHorizontally,
                    ),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    recentEntries.take(8).forEach { entry ->
                        Column(
                            modifier = Modifier.width(64.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            val siteColor = try {
                                Color(android.graphics.Color.parseColor(entry.colorHex))
                            } catch (_: IllegalArgumentException) {
                                BrowserTheme.colorScheme.primary
                            }
                            val siteTextColor =
                                if (android.graphics.Color.luminance(siteColor.toArgb()) > 0.45f) {
                                    Color(0xFF171717)
                                } else {
                                    Color.White
                                }
                            Surface(
                                onClick = { onNavigateRecent(entry.url) },
                                shape = CircleShape,
                                color = siteColor,
                                modifier = Modifier
                                    .size(52.dp)
                                    .semantics {
                                        contentDescription = "Open ${entry.title}"
                                        role = Role.Button
                                    },
                            ) {
                                Box(contentAlignment = Alignment.Center) {
                                    Text(
                                        text = entry.initial.take(1).uppercase(),
                                        style = BrowserTheme.typography.titleMedium,
                                        fontWeight = FontWeight.Medium,
                                        color = siteTextColor,
                                    )
                                }
                            }
                            Spacer(Modifier.height(8.dp))
                            Text(
                                text = entry.title,
                                style = BrowserTheme.typography.labelMedium,
                                color = BrowserTheme.colorScheme.onSurface,
                                maxLines = 2,
                                minLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(24.dp))
            HorizontalDivider(color = BrowserTheme.colorScheme.outlineVariant)
            Spacer(Modifier.height(20.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                EssentialsLibraryAction(
                    icon = Icons.Default.Bookmarks,
                    label = "Bookmarks",
                    onClick = onOpenBookmarks,
                    modifier = Modifier.weight(1f),
                )
                EssentialsLibraryAction(
                    icon = Icons.Default.History,
                    label = "History",
                    onClick = onOpenHistory,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

@Composable
private fun EssentialsLibraryAction(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        onClick = onClick,
        shape = BrowserTheme.shapes.medium,
        color = BrowserTheme.colorScheme.surfaceContainerLow,
        border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
        modifier = modifier.heightIn(min = 56.dp),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                icon,
                contentDescription = null,
                tint = BrowserTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
            Text(
                text = label,
                style = BrowserTheme.typography.bodyMedium,
                color = BrowserTheme.colorScheme.onSurface,
            )
        }
    }
}

@Composable
internal fun BrowserDownloadStatus(
    item: DownloadItem,
    onClick: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val state = item.state
    val progress = when (state) {
        is DownloadState.Active -> state.totalBytes
            ?.takeIf { it > 0L }
            ?.let { (state.downloadedBytes.toFloat() / it).coerceIn(0f, 1f) }
        else -> null
    }
    val status = when (state) {
        is DownloadState.Active -> "Downloading"
        is DownloadState.Queued -> "Queued"
        is DownloadState.MetadataAcquiring -> "Preparing torrent"
        is DownloadState.Recovering -> "Recovering download"
        is DownloadState.Seeding -> "Seeding"
        else -> return
    }
    val detail = when (state) {
        is DownloadState.Active -> {
            val total = state.totalBytes
            if (total != null && total > 0L) {
                "${progress?.let { (it * 100).toInt() } ?: 0}% · ${formatDownloadSize(state.downloadedBytes)} / ${formatDownloadSize(total)}"
            } else {
                "${formatDownloadSize(state.downloadedBytes)} downloaded"
            }
        }
        is DownloadState.Seeding -> state.totalBytes?.let { formatDownloadSize(it) }
        else -> null
    }

    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
        color = BrowserTheme.colorScheme.surfaceContainerHigh,
        tonalElevation = 4.dp,
        modifier = modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(
                    Icons.Default.Download,
                    contentDescription = "Download status",
                    tint = BrowserTheme.colorScheme.primary,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(12.dp))
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = item.fileName,
                        style = BrowserTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = buildString {
                            append(status)
                            detail?.let { append(" · ").append(it) }
                        },
                        style = BrowserTheme.typography.labelSmall,
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = "Downloads",
                    style = BrowserTheme.typography.labelMedium,
                    color = BrowserTheme.colorScheme.primary,
                )
                IconButton(
                    onClick = onDismiss,
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        Icons.Default.Close,
                        contentDescription = "Dismiss download status",
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
            if (state is DownloadState.Active) {
                if (progress != null) {
                    LinearProgressIndicator(
                        progress = { progress },
                        modifier = Modifier.fillMaxWidth(),
                    )
                } else {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
            }
        }
    }
}


@Composable
internal fun BrowserBottomBar(
    canGoBack: Boolean,
    tabCount: Int,
    ongoingDownloadCount: Int,
    onBack: () -> Unit,
    onHome: () -> Unit,
    onDownloads: () -> Unit,
    onTabs: () -> Unit,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        color = BrowserTheme.colorScheme.surface,
        border = BorderStroke(0.5.dp, BrowserTheme.colorScheme.outlineVariant),
        modifier = modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom))
                .heightIn(min = 68.dp)
                .padding(horizontal = 4.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceAround,
        ) {
            // 1. Back button
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.weight(1f),
            ) {
                IconButton(
                    onClick = onBack,
                    enabled = canGoBack,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = "Back",
                        tint = if (canGoBack) BrowserTheme.colorScheme.onSurface
                        else BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f),
                        modifier = Modifier.size(20.dp),
                    )
                }
                Text(
                    "Back",
                    style = BrowserTheme.typography.labelSmall,
                    color = if (canGoBack) BrowserTheme.colorScheme.onSurfaceVariant
                    else BrowserTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.38f),
                    maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }

            // 2. Home button
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.weight(1f),
            ) {
                IconButton(
                    onClick = onHome,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        Icons.Default.Home,
                        contentDescription = "Home",
                        tint = BrowserTheme.colorScheme.onSurface,
                        modifier = Modifier.size(20.dp),
                    )
                }
                Text(
                    "Home",
                    style = BrowserTheme.typography.labelSmall,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }

            // 3. Tabs badge
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.weight(1f),
            ) {
                IconButton(
                    onClick = onTabs,
                    modifier = Modifier
                        .size(48.dp)
                        .semantics {
                            contentDescription = if (tabCount == 1) {
                                "Tabs, 1 tab"
                            } else {
                                "Tabs, $tabCount tabs"
                            }
                        },
                ) {
                    Surface(
                        shape = BrowserTheme.shapes.large,
                        border = BorderStroke(1.5.dp, BrowserTheme.colorScheme.onSurface),
                        color = Color.Transparent,
                        modifier = Modifier.size(22.dp),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Text(
                                text = if (tabCount > 99) "∞" else tabCount.toString(),
                                style = BrowserTheme.typography.labelSmall.copy(
                                    fontWeight = FontWeight.Medium,
                                    fontSize = 11.sp,
                                ),
                                color = BrowserTheme.colorScheme.onSurface,
                            )
                        }
                    }
                }
                Text(
                    "Tabs",
                    style = BrowserTheme.typography.labelSmall,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }

            // 4. Downloads
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.weight(1f),
            ) {
                IconButton(
                    onClick = onDownloads,
                    modifier = Modifier.size(48.dp),
                ) {
                    BadgedBox(
                        badge = {
                            if (ongoingDownloadCount > 0) {
                                Badge {
                                    Text(if (ongoingDownloadCount > 99) "99+" else ongoingDownloadCount.toString())
                                }
                            }
                        },
                    ) {
                        Icon(
                            Icons.Default.Download,
                            contentDescription = if (ongoingDownloadCount > 0) {
                                "Downloads, $ongoingDownloadCount in progress"
                            } else {
                                "Downloads"
                            },
                            tint = BrowserTheme.colorScheme.onSurface,
                            modifier = Modifier.size(20.dp),
                        )
                    }
                }
                Text(
                    "Downloads",
                    style = BrowserTheme.typography.labelSmall,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }

            // 5. Browser menu
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.weight(1f),
            ) {
                IconButton(
                    onClick = onMenu,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        Icons.Default.MoreVert,
                        contentDescription = "Menu",
                        tint = BrowserTheme.colorScheme.onSurface,
                        modifier = Modifier.size(20.dp),
                    )
                }
                Text(
                    "Menu",
                    style = BrowserTheme.typography.labelSmall,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    modifier = Modifier.clearAndSetSemantics {},
                )
            }
        }
    }
}


@Composable
private fun BrowserMenuSheet(
    activeTab: TabState?,
    uiState: BrowserUiState,
    browserAccentColor: Color,
    onDismiss: () -> Unit,
    onNavigateHome: () -> Unit,
    onGoBack: () -> Unit,
    onGoForward: () -> Unit,
    onReload: () -> Unit,
    onToggleBookmark: () -> Unit,
    onDownloadMedia: () -> Unit,
    onNewTab: () -> Unit,
    onOpenTabs: () -> Unit,
    onFindInPage: () -> Unit,
    onSharePage: () -> Unit,
    onCopyUrl: () -> Unit,
    onOpenExternally: () -> Unit,
    onToggleDesktopSite: () -> Unit,
    onOpenTrackerDetails: () -> Unit,
    onOpenAdBlockingSettings: () -> Unit,
    onOpenPrivacySettings: () -> Unit,
    onOpenBookmarks: () -> Unit,
    onOpenHistory: () -> Unit,
    onOpenDownloads: () -> Unit,
    onOpenFetchxRemote: () -> Unit,
    onOpenExtensions: () -> Unit,
    onOpenSpaces: () -> Unit,
    onOpenThemePicker: () -> Unit,
    onToggleCompactMode: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenStorage: () -> Unit,
    onOpenUpdates: () -> Unit,
) {
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        modifier = Modifier.zIndex(20f),
        dragHandle = null,
        shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
        containerColor = BrowserTheme.colorScheme.surface,
        contentColor = BrowserTheme.colorScheme.onSurface,
        scrimColor = BrowserTheme.colorScheme.scrim.copy(alpha = 0.5f),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(bottom = 32.dp),
        ) {
            // ── Header ─────────────────────────────────────────────────────
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Surface(
                        shape = BrowserTheme.shapes.small,
                        color = browserAccentColor,
                        modifier = Modifier.size(24.dp),
                    ) {}
                    Spacer(Modifier.width(10.dp))
                    Text(
                        "FetchX",
                        style = BrowserTheme.typography.titleMedium.copy(
                            fontWeight = FontWeight.Medium,
                        ),
                        color = BrowserTheme.colorScheme.onSurface,
                    )
                }
                IconButton(
                    onClick = onDismiss,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        Icons.Default.Close,
                        contentDescription = "Close menu",
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            // Quick Actions Grid (labeled icon buttons)
            Surface(
                color = BrowserTheme.colorScheme.surfaceContainer,
                shape = BrowserTheme.shapes.small,
                border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp),
            ) {
                val isBookmarked = uiState.isCurrentPageBookmarked
                val canBookmark = activeTab?.let { tab ->
                    (tab.url.startsWith("http://") || tab.url.startsWith("https://")) && !tab.isLoading
                } == true
                val canDownload = activeTab?.url?.startsWith("http://") == true ||
                    activeTab?.url?.startsWith("https://") == true

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // Back
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.clickable(
                            enabled = activeTab?.canGoBack == true,
                            onClick = onGoBack,
                        ),
                    ) {
                        Surface(
                            shape = BrowserTheme.shapes.small,
                            color = if (activeTab?.canGoBack == true) BrowserTheme.colorScheme.surfaceVariant
                                   else BrowserTheme.colorScheme.surface,
                            modifier = Modifier.size(48.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    Icons.AutoMirrored.Filled.ArrowBack,
                                    contentDescription = "Back",
                                    tint = if (activeTab?.canGoBack == true) BrowserTheme.colorScheme.onSurface
                                           else BrowserTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        Text("Back", style = BrowserTheme.typography.labelSmall,
                            color = BrowserTheme.colorScheme.onSurfaceVariant)
                    }
                    // Forward remains available here while the main bar stays compact.
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.clickable(
                            enabled = activeTab?.canGoForward == true,
                            onClick = onGoForward,
                        ),
                    ) {
                        Surface(
                            shape = BrowserTheme.shapes.small,
                            color = if (activeTab?.canGoForward == true) BrowserTheme.colorScheme.surfaceVariant
                                   else BrowserTheme.colorScheme.surface,
                            modifier = Modifier.size(48.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    Icons.AutoMirrored.Filled.ArrowForward,
                                    contentDescription = "Forward",
                                    tint = if (activeTab?.canGoForward == true) BrowserTheme.colorScheme.onSurface
                                           else BrowserTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        Text(
                            "Forward",
                            style = BrowserTheme.typography.labelSmall,
                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    // Reload
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.clickable(onClick = onReload),
                    ) {
                        Surface(
                            shape = BrowserTheme.shapes.small,
                            color = BrowserTheme.colorScheme.surfaceVariant,
                            modifier = Modifier.size(48.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    if (activeTab?.isLoading == true) Icons.Default.Close
                                    else Icons.Default.Refresh,
                                    contentDescription = browserLoadingActionDescription(activeTab?.isLoading == true),
                                    tint = BrowserTheme.colorScheme.onSurface, modifier = Modifier.size(20.dp))
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        Text(
                            browserLoadingActionLabel(activeTab?.isLoading == true),
                            style = BrowserTheme.typography.labelSmall,
                            color = BrowserTheme.colorScheme.onSurfaceVariant)
                    }
                    // Bookmark
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.clickable(
                            enabled = canBookmark,
                            onClick = onToggleBookmark,
                        ),
                    ) {
                        Surface(
                            shape = BrowserTheme.shapes.small,
                            color = if (isBookmarked) BrowserTheme.colorScheme.primaryContainer
                                   else if (canBookmark) BrowserTheme.colorScheme.surfaceVariant
                                   else BrowserTheme.colorScheme.surface,
                            border = if (isBookmarked) BorderStroke(1.dp, BrowserTheme.colorScheme.primary) else null,
                            modifier = Modifier.size(48.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    if (isBookmarked) Icons.Default.Star else Icons.Default.StarOutline,
                                    contentDescription = if (isBookmarked) "Remove bookmark" else "Bookmark",
                                    tint = if (isBookmarked) BrowserTheme.colorScheme.onPrimaryContainer
                                           else if (canBookmark) BrowserTheme.colorScheme.onSurface
                                           else BrowserTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        Text(if (isBookmarked) "Saved" else "Save",
                            style = BrowserTheme.typography.labelSmall,
                            color = if (isBookmarked) BrowserTheme.colorScheme.primary
                                   else BrowserTheme.colorScheme.onSurfaceVariant)
                    }
                    // Download
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        modifier = Modifier.clickable(
                            enabled = canDownload,
                            onClick = onDownloadMedia,
                        ),
                    ) {
                        Surface(
                            shape = BrowserTheme.shapes.small,
                            color = if (canDownload) BrowserTheme.colorScheme.primaryContainer
                                   else BrowserTheme.colorScheme.surface,
                            border = if (canDownload) BorderStroke(1.dp, BrowserTheme.colorScheme.primary) else null,
                            modifier = Modifier.size(48.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    Icons.Default.Download,
                                    contentDescription = "Download",
                                    tint = if (canDownload) BrowserTheme.colorScheme.onPrimaryContainer
                                           else BrowserTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        Text("Download", style = BrowserTheme.typography.labelSmall,
                            color = if (canDownload) BrowserTheme.colorScheme.primary
                                   else BrowserTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }

            Spacer(Modifier.height(12.dp))

            if (activeTab != null) {
                val canUseWebPageActions = isHttpOrHttpsPageUrl(activeTab.url)
                Text(
                    text = "Page",
                    style = BrowserTheme.typography.labelMedium,
                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp),
                )
                BrowserMenuItemRow(
                    icon = Icons.Default.FindInPage,
                    title = "Find in page",
                    iconTint = BrowserTheme.colorScheme.onSurface,
                    onClick = onFindInPage,
                )
                BrowserMenuItemRow(
                    icon = Icons.Default.Share,
                    title = "Share page",
                    iconTint = BrowserTheme.colorScheme.onSurface,
                    enabled = canUseWebPageActions,
                    onClick = onSharePage,
                )
                BrowserMenuItemRow(
                    icon = Icons.Default.ContentCopy,
                    title = "Copy URL",
                    iconTint = BrowserTheme.colorScheme.onSurface,
                    enabled = canUseWebPageActions,
                    onClick = onCopyUrl,
                )
                BrowserMenuItemRow(
                    icon = Icons.Default.OpenInBrowser,
                    title = "Open in external browser",
                    iconTint = BrowserTheme.colorScheme.onSurface,
                    enabled = canUseWebPageActions,
                    onClick = onOpenExternally,
                )
                BrowserMenuItemRow(
                    icon = Icons.Default.DesktopWindows,
                    title = "Desktop site",
                    iconTint = BrowserTheme.colorScheme.onSurface,
                    badgeText = if (activeTab.desktopSiteEnabled) "On" else "Off",
                    badgeColor = if (activeTab.desktopSiteEnabled) {
                        BrowserTheme.colorScheme.primaryContainer
                    } else {
                        BrowserTheme.colorScheme.surfaceVariant
                    },
                    enabled = canUseWebPageActions,
                    onClick = onToggleDesktopSite,
                )
                Spacer(Modifier.height(8.dp))
            }

            // ── Section: Tabs & Viewing ────────────────────────────────────
            Text(
                text = "Tabs & viewing",
                style = BrowserTheme.typography.labelMedium,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp),
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Add,
                title = "New Tab",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onNewTab,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.GridView,
                title = "Tabs Overview",
                iconTint = BrowserTheme.colorScheme.onSurface,
                badgeText = "${uiState.tabs.size} open",
                onClick = onOpenTabs,
            )
            Spacer(Modifier.height(8.dp))

            // ── Section: Privacy & Security ────────────────────────────────
            Text(
                text = "Privacy & security",
                style = BrowserTheme.typography.labelMedium,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp),
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Shield,
                title = "Tracking Protection",
                iconTint = BrowserTheme.colorScheme.onSurface,
                badgeText = "${uiState.activeTabBlockedRequests} blocked",
                badgeColor = BrowserTheme.colorScheme.tertiaryContainer,
                onClick = onOpenTrackerDetails,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Security,
                title = "Ad blocking",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenAdBlockingSettings,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Security,
                title = "Privacy & Security",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenPrivacySettings,
            )

            Spacer(Modifier.height(8.dp))

            // ── Section: Library ───────────────────────────────────────────
            Text(
                text = "Library",
                style = BrowserTheme.typography.labelMedium,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp),
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Download,
                title = "Downloads",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenDownloads,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Bookmarks,
                title = "Bookmarks",
                iconTint = BrowserTheme.colorScheme.onSurface,
                badgeText = if (uiState.bookmarks.isNotEmpty()) "${uiState.bookmarks.size}" else null,
                onClick = onOpenBookmarks,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.History,
                title = "History",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenHistory,
            )

            Spacer(Modifier.height(8.dp))

            // ── Section: Preferences ───────────────────────────────────────
            Text(
                text = "Preferences",
                style = BrowserTheme.typography.labelMedium,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 6.dp),
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Extension,
                title = "FetchX Remote",
                subtitle = "Connect or add a download",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenFetchxRemote,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Extension,
                title = "Extensions",
                iconTint = BrowserTheme.colorScheme.onSurface,
                badgeText = if (uiState.extensionManagerState.extensions.isNotEmpty())
                    "${uiState.extensionManagerState.extensions.size}" else null,
                onClick = onOpenExtensions,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Workspaces,
                title = "Spaces & Profiles",
                subtitle = uiState.selectedProfile?.name ?: "Default",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenSpaces,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Palette,
                title = "Theme & Appearance",
                iconTint = BrowserTheme.colorScheme.onSurface,
                onClick = onOpenThemePicker,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Fullscreen,
                title = "Compact Mode",
                iconTint = BrowserTheme.colorScheme.onSurfaceVariant,
                onClick = onToggleCompactMode,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Settings,
                title = "Settings",
                iconTint = BrowserTheme.colorScheme.onSurfaceVariant,
                onClick = onOpenSettings,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Storage,
                title = "Storage Usage",
                iconTint = BrowserTheme.colorScheme.onSurfaceVariant,
                onClick = onOpenStorage,
            )
            BrowserMenuItemRow(
                icon = Icons.Default.Update,
                title = "Check for Updates",
                iconTint = BrowserTheme.colorScheme.onSurfaceVariant,
                onClick = onOpenUpdates,
            )
        }
    }
}

@Composable
internal fun FindInPagePanel(
    state: FindInPageState,
    focusRequester: FocusRequester,
    onQueryChange: (String) -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onClear: () -> Unit,
    onClose: () -> Unit,
) {
    val keyboardController = LocalSoftwareKeyboardController.current
    Popup(
        alignment = Alignment.TopCenter,
        onDismissRequest = onClose,
        properties = PopupProperties(
            focusable = true,
            dismissOnBackPress = true,
            dismissOnClickOutside = false,
        ),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 8.dp, vertical = 8.dp),
            shape = BrowserTheme.shapes.large,
            color = BrowserTheme.colorScheme.surfaceContainerHigh,
            contentColor = BrowserTheme.colorScheme.onSurface,
            border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "Find in page",
                        style = BrowserTheme.typography.titleSmall,
                        modifier = Modifier.weight(1f),
                    )
                    IconButton(
                        onClick = onClose,
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            Icons.Default.Close,
                            contentDescription = "Close Find in page",
                            tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedTextField(
                        value = state.query,
                        onValueChange = onQueryChange,
                        modifier = Modifier
                            .weight(1f)
                            .focusRequester(focusRequester),
                        placeholder = { Text("Search this page") },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(
                            onSearch = {
                                keyboardController?.hide()
                                if (state.totalMatches > 0) onNext()
                            },
                        ),
                        trailingIcon = {
                            if (state.query.isNotEmpty()) {
                                IconButton(
                                    onClick = onClear,
                                    modifier = Modifier.size(48.dp),
                                ) {
                                    Icon(
                                        Icons.Default.Clear,
                                        contentDescription = "Clear search",
                                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        },
                    )
                    if (state.query.isNotBlank()) {
                        Text(
                            text = if (state.error != null) "—"
                            else "${if (state.found) state.currentMatch else 0} / ${state.totalMatches}",
                            style = BrowserTheme.typography.labelLarge,
                            color = if (state.error != null) BrowserTheme.colorScheme.error
                            else BrowserTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.semantics {
                                contentDescription = state.error
                                    ?: "${if (state.found) state.currentMatch else 0} of ${state.totalMatches} matches"
                                liveRegion = LiveRegionMode.Polite
                            },
                        )
                    }
                }
                state.error?.let { error ->
                    Text(
                        text = error,
                        style = BrowserTheme.typography.bodySmall,
                        color = BrowserTheme.colorScheme.error,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    IconButton(
                        onClick = onPrevious,
                        enabled = state.query.isNotBlank() && state.totalMatches > 0,
                        modifier = Modifier
                            .size(48.dp)
                            .semantics { contentDescription = "Previous match" },
                    ) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowBack,
                            contentDescription = null,
                            tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    IconButton(
                        onClick = onNext,
                        enabled = state.query.isNotBlank() && state.totalMatches > 0,
                        modifier = Modifier
                            .size(48.dp)
                            .semantics { contentDescription = "Next match" },
                    ) {
                        Icon(
                            Icons.AutoMirrored.Filled.ArrowForward,
                            contentDescription = null,
                            tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun BrowserMenuItemRow(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    title: String,
    subtitle: String? = null,
    badgeText: String? = null,
    badgeColor: Color? = null,
    iconTint: Color? = null,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val resolvedIconTint = iconTint ?: BrowserTheme.colorScheme.onSurfaceVariant
    Surface(
        onClick = onClick,
        enabled = enabled,
        color = BrowserTheme.colorScheme.surface,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp)
                .padding(horizontal = 20.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Surface(
                shape = BrowserTheme.shapes.small,
                color = resolvedIconTint.copy(alpha = 0.12f),
                modifier = Modifier.size(36.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        icon,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                        tint = if (enabled) resolvedIconTint
                               else BrowserTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                    )
                }
            }
            Spacer(Modifier.width(14.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = BrowserTheme.typography.bodyMedium.copy(
                        fontWeight = FontWeight.Medium,
                    ),
                    color = if (enabled) BrowserTheme.colorScheme.onSurface
                           else BrowserTheme.colorScheme.onSurface.copy(alpha = 0.38f),
                )
                if (!subtitle.isNullOrBlank()) {
                    Text(
                        text = subtitle,
                        style = BrowserTheme.typography.labelSmall,
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (!badgeText.isNullOrBlank()) {
                Surface(
                    shape = BrowserTheme.shapes.extraSmall,
                    color = badgeColor ?: BrowserTheme.colorScheme.surfaceVariant,
                ) {
                    Text(
                        text = badgeText,
                        style = BrowserTheme.typography.labelSmall.copy(
                            fontWeight = FontWeight.Medium,
                        ),
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun SpaceSwitcherDialog(
    profiles: List<BrowserProfile>,
    selectedProfileId: String,
    onSelect: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Spaces") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                profiles.forEach { profile ->
                    val isSelected = profile.id == selectedProfileId
                    val accentColor = try {
                        Color(android.graphics.Color.parseColor(profile.accent))
                    } catch (_: Exception) { BrowserTheme.colorScheme.primary }
                    Surface(
                        onClick = { onSelect(profile.id) },
                        shape = BrowserTheme.shapes.medium,
                        color = if (isSelected)
                            accentColor.copy(alpha = 0.15f)
                        else BrowserTheme.colorScheme.surfaceVariant,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.padding(12.dp),
                        ) {
                            Surface(
                                shape = CircleShape,
                                color = accentColor,
                                modifier = Modifier.size(24.dp),
                            ) {}
                            Column(
                                modifier = Modifier.weight(1f).padding(start = 12.dp),
                            ) {
                                Text(profile.name, style = BrowserTheme.typography.bodyMedium)
                                Text(
                                    profile.description,
                                    style = BrowserTheme.typography.bodySmall,
                                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            if (isSelected) {
                                Icon(
                                    Icons.Default.Star, null,
                                    tint = accentColor,
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text("Close") } },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ThemePickerDialog(
    currentSeed: Long,
    onApply: (Long) -> Unit,
    onDismiss: () -> Unit,
) {
    val presets = listOf(
        "Forest" to 0xFF294537L,
        "Violet" to 0xFF766B96L,
        "Emerald" to 0xFF4E8063L,
        "Sunset" to 0xFFA66B4FL,
        "Rose" to 0xFFA65F6DL,
        "Teal" to 0xFF4D8182L,
        "Amber" to 0xFF9A7A3FL,
        "Indigo" to 0xFF596C9CL,
        "Crimson" to 0xFFA34F54L,
        "Sage" to 0xFF6D8061L,
    )
    var selectedSeed by remember { mutableLongStateOf(currentSeed) }
    var hue by remember {
        val hsv = FloatArray(3)
        android.graphics.Color.colorToHSV(selectedSeed.toInt(), hsv)
        mutableStateOf(hsv[0])
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Theme color") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
                // Preview swatch
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Surface(
                        shape = CircleShape,
                        color = Color(selectedSeed),
                        modifier = Modifier.size(48.dp),
                    ) {}
                    Column {
                        Text("Primary color", style = BrowserTheme.typography.labelMedium)
                        Text(
                            "#%06X".format(selectedSeed.and(0xFFFFFFL).toInt()),
                            style = BrowserTheme.typography.bodySmall,
                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                // Hue slider
                Text("Hue", style = BrowserTheme.typography.labelMedium)
                Slider(
                    value = hue,
                    onValueChange = { newHue ->
                        hue = newHue
                        val hsv = floatArrayOf(newHue, 0.36f, 0.78f)
                        val argb = android.graphics.Color.HSVToColor(hsv)
                        selectedSeed = (0xFF000000L or (argb.toLong() and 0xFFFFFFL))
                    },
                    valueRange = 0f..360f,
                    modifier = Modifier.fillMaxWidth(),
                )
                // Preset dots
                Text("Presets", style = BrowserTheme.typography.labelMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    presets.forEach { (name, seed) ->
                        val isActive = selectedSeed == seed
                        Surface(
                            onClick = {
                                selectedSeed = seed
                                val hsv = FloatArray(3)
                                android.graphics.Color.colorToHSV(seed.toInt(), hsv)
                                hue = hsv[0]
                            },
                            shape = CircleShape,
                            color = Color(seed),
                            border = if (isActive)
                                androidx.compose.foundation.BorderStroke(2.dp, BrowserTheme.colorScheme.onBackground)
                            else null,
                            modifier = Modifier
                                .size(48.dp)
                                .padding(6.dp)
                                .semantics {
                                    contentDescription = name
                                    selected = isActive
                                },
                        ) {}
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { onApply(selectedSeed) }) { Text("Apply") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}


@Composable
fun SearchEngineIcon(
    engine: SearchEngine,
    modifier: Modifier = Modifier,
    size: androidx.compose.ui.unit.Dp = 20.dp,
) {
    Surface(
        shape = BrowserTheme.shapes.small,
        color = BrowserTheme.colorScheme.surfaceVariant,
        border = BorderStroke(0.5.dp, BrowserTheme.colorScheme.outlineVariant),
        modifier = modifier.size(size),
    ) {
        Box(contentAlignment = Alignment.Center) {
            when (engine) {
                SearchEngine.GOOGLE -> {
                    Text(
                        text = "G",
                        style = BrowserTheme.typography.labelMedium.copy(
                            fontWeight = FontWeight.Medium,
                            fontSize = (size.value * 0.55f).sp,
                            lineHeight = (size.value * 0.55f).sp,
                        ),
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
                SearchEngine.BING -> {
                    Text(
                        text = "b",
                        style = BrowserTheme.typography.labelMedium.copy(
                            fontWeight = FontWeight.Medium,
                            fontSize = (size.value * 0.58f).sp,
                            lineHeight = (size.value * 0.58f).sp,
                        ),
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
                SearchEngine.DUCKDUCKGO -> {
                    Text(
                        text = "D",
                        style = BrowserTheme.typography.labelMedium.copy(
                            fontWeight = FontWeight.Medium,
                            fontSize = (size.value * 0.55f).sp,
                            lineHeight = (size.value * 0.55f).sp,
                        ),
                        color = BrowserTheme.colorScheme.onSurfaceVariant,
                    )
                }
                SearchEngine.BRAVE -> {
                    Icon(
                        Icons.Default.Shield,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.60f),
                    )
                }
                SearchEngine.STARTPAGE -> {
                    Icon(
                        Icons.Default.Search,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.60f),
                    )
                }
                SearchEngine.ECOSIA -> {
                    Icon(
                        Icons.Default.Eco,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.60f),
                    )
                }
                SearchEngine.KAGI -> {
                    Icon(
                        Icons.Default.Star,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.60f),
                    )
                }
                SearchEngine.MOJEEK -> {
                    Icon(
                        Icons.Default.Explore,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.60f),
                    )
                }
                SearchEngine.WIKIPEDIA -> {
                    Icon(
                        Icons.AutoMirrored.Filled.MenuBook,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.55f),
                    )
                }
                SearchEngine.YOUTUBE -> {
                    Icon(
                        Icons.Default.PlayArrow,
                        contentDescription = engine.displayName,
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(size * 0.62f),
                    )
                }
            }
        }
    }
}


@Composable
private fun SearchEngineSelectorDialog(
    current: SearchEngine,
    onSelect: (SearchEngine) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Search engine") },
        text = {
            LazyColumn(modifier = Modifier.fillMaxWidth()) {
                items(SearchEngine.entries) { engine ->
                    val isSelected = engine == current
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { onSelect(engine) }
                            .padding(vertical = 10.dp, horizontal = 4.dp),
                    ) {
                        SearchEngineIcon(
                            engine = engine,
                            size = 32.dp,
                        )
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .padding(start = 12.dp),
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(
                                    engine.displayName,
                                    style = BrowserTheme.typography.bodyMedium,
                                )
                                if (engine.isPrivate) {
                                    Surface(
                                        color = BrowserTheme.colorScheme.tertiaryContainer,
                                        shape = BrowserTheme.shapes.extraSmall,
                                        modifier = Modifier.padding(start = 6.dp),
                                    ) {
                                        Text(
                                            "private",
                                            style = BrowserTheme.typography.labelSmall,
                                            color = BrowserTheme.colorScheme.onTertiaryContainer,
                                            modifier = Modifier.padding(horizontal = 4.dp, vertical = 1.dp),
                                        )
                                    }
                                }
                            }
                            Text(
                                engine.homepage.removePrefix("https://"),
                                style = BrowserTheme.typography.bodySmall,
                                color = BrowserTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (isSelected) {
                            Icon(
                                Icons.Default.Star,
                                contentDescription = "Selected",
                                tint = BrowserTheme.colorScheme.primary,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                    }
                    if (engine != SearchEngine.entries.last()) HorizontalDivider()
                }
            }
        },
        confirmButton = {},
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}

@OptIn(ExperimentalMaterialApi::class)
@Composable
internal fun TabGridSheet(
    tabs: List<TabState>,
    activeTabId: String?,
    profiles: List<BrowserProfile> = emptyList(),
    selectedProfileId: String = "default",
    onSelect: (String) -> Unit,
    onClose: (String) -> Unit,
    onCloseAll: (String?) -> Unit,
    onNewTab: (String) -> Unit,
    onDismiss: () -> Unit,
    onOpenBrowserMenu: () -> Unit,
) {
    var searchQuery by rememberSaveable { mutableStateOf("") }
    var showSearchField by rememberSaveable { mutableStateOf(false) }
    var filterSpaceId by rememberSaveable { mutableStateOf<String?>(null) }
    var showCloseAllConfirm by remember { mutableStateOf(false) }
    var showMenu by remember { mutableStateOf(false) }

    val visibleTabs = remember(tabs, searchQuery, filterSpaceId) {
        filterVisibleTabs(tabs, searchQuery, filterSpaceId)
    }

    val backgroundColor = BrowserTheme.colorScheme.background
    val cardBg = BrowserTheme.colorScheme.surfaceContainer
    val cardBorder = BrowserTheme.colorScheme.outlineVariant
    val previewSurfaceColor = BrowserTheme.colorScheme.surfaceContainerLow
    val primaryTextColor = BrowserTheme.colorScheme.onSurface
    val secondaryTextColor = BrowserTheme.colorScheme.onSurfaceVariant
    val browserAccentColor = BrowserTheme.colorScheme.primary

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier.fillMaxSize(),
            color = backgroundColor,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .windowInsetsPadding(WindowInsets.safeDrawing),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(horizontal = 14.dp),
                ) {
                    // ── Modern Browser Tab Switcher App Bar ─────────────────────
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = 10.dp, bottom = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        // Tab count stays secondary to the title.
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = "Tabs",
                                style = BrowserTheme.typography.titleLarge,
                                fontWeight = FontWeight.Medium,
                                color = primaryTextColor,
                            )
                            Text(
                                text = "${tabs.size} open",
                                style = BrowserTheme.typography.labelMedium,
                                color = secondaryTextColor,
                            )
                        }

                        // Keep tab-level actions limited to search, options, and Done.
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            // Search toggle
                            IconButton(
                                onClick = { showSearchField = !showSearchField },
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(
                                    Icons.Default.Search,
                                    contentDescription = "Search tabs",
                                    tint = if (showSearchField || searchQuery.isNotEmpty()) browserAccentColor else secondaryTextColor,
                                    modifier = Modifier.size(20.dp),
                                )
                            }

                            // Overflow menu
                            Box {
                                IconButton(
                                    onClick = { showMenu = true },
                                    modifier = Modifier.size(48.dp),
                                ) {
                                    Icon(
                                        Icons.Default.MoreVert,
                                        contentDescription = "Tab options",
                                        tint = secondaryTextColor,
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                                DropdownMenu(
                                    expanded = showMenu,
                                    onDismissRequest = { showMenu = false },
                                ) {
                                    if (visibleTabs.isEmpty()) {
                                        DropdownMenuItem(
                                            text = { Text("New tab") },
                                            leadingIcon = { Icon(Icons.Default.Add, null) },
                                            onClick = {
                                                showMenu = false
                                                onNewTab(filterSpaceId ?: selectedProfileId)
                                            },
                                        )
                                    }
                                    if (visibleTabs.isNotEmpty()) {
                                        DropdownMenuItem(
                                            text = { Text("Close all tabs", color = BrowserTheme.colorScheme.error) },
                                            leadingIcon = { Icon(Icons.Default.Close, null, tint = BrowserTheme.colorScheme.error) },
                                            onClick = {
                                                showMenu = false
                                                showCloseAllConfirm = true
                                            },
                                        )
                                    }
                                }
                            }

                            TextButton(
                                onClick = onDismiss,
                                modifier = Modifier.heightIn(min = 48.dp),
                                contentPadding = PaddingValues(horizontal = 8.dp),
                            ) {
                                Text(
                                    text = "Done",
                                    fontWeight = FontWeight.Medium,
                                    color = browserAccentColor,
                                )
                            }
                        }
                    }

                    // ── Search Tabs Input (Collapsible) ─────────────────────
                    if (showSearchField || searchQuery.isNotEmpty()) {
                        OutlinedTextField(
                            value = searchQuery,
                            onValueChange = { searchQuery = it },
                            modifier = Modifier
                                .fillMaxWidth()
                                .testTag("tab-grid-search")
                                .padding(bottom = 10.dp),
                            singleLine = true,
                            placeholder = { Text("Search your tabs", color = secondaryTextColor) },
                            leadingIcon = {
                                Icon(Icons.Default.Search, contentDescription = null, tint = secondaryTextColor)
                            },
                            trailingIcon = {
                                IconButton(onClick = {
                                    searchQuery = ""
                                    showSearchField = false
                                }) {
                                    Icon(Icons.Default.Close, contentDescription = "Close search", tint = secondaryTextColor)
                                }
                            },
                            shape = BrowserTheme.shapes.small,
                            colors = browserOutlinedTextFieldColors(
                                focusedContainerColor = BrowserTheme.colorScheme.surfaceContainer,
                                focusedBorderColor = browserAccentColor.copy(alpha = 0.6f),
                                unfocusedBorderColor = cardBorder.copy(alpha = 0.6f),
                                focusedTextColor = primaryTextColor,
                            ),
                        )
                    }

                    // ── Space / Profile Filter Chips ────────────────────────
                    if (profiles.isNotEmpty()) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(bottom = 10.dp)
                                .horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            val isAllSelected = filterSpaceId == null
                            Surface(
                                onClick = { filterSpaceId = null },
                                modifier = Modifier
                                    .testTag("tab-space-filter-all")
                                    .heightIn(min = 48.dp)
                                    .semantics { selected = isAllSelected },
                                shape = CircleShape,
                                color = if (isAllSelected) {
                                    BrowserTheme.colorScheme.surfaceContainerHigh
                                } else {
                                    BrowserTheme.colorScheme.surfaceContainer
                                },
                                border = BorderStroke(
                                    1.dp,
                                    if (isAllSelected) browserAccentColor.copy(alpha = 0.55f) else cardBorder.copy(alpha = 0.6f),
                                ),
                            ) {
                                Text(
                                    text = "All spaces · ${tabs.size}",
                                    style = BrowserTheme.typography.labelMedium,
                                    color = if (isAllSelected) primaryTextColor else secondaryTextColor,
                                    fontWeight = if (isAllSelected) FontWeight.Medium else FontWeight.Normal,
                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                                )
                            }

                            profiles.forEach { profile ->
                                val isSelected = filterSpaceId == profile.id
                                val profileColor = try {
                                    Color(android.graphics.Color.parseColor(profile.accent))
                                } catch (_: Exception) {
                                    browserAccentColor
                                }
                                val count = tabs.count { it.spaceId == profile.id }
                                Surface(
                                    onClick = { filterSpaceId = profile.id },
                                    modifier = Modifier
                                        .testTag("tab-space-filter-${profile.id}")
                                        .heightIn(min = 48.dp)
                                        .semantics { selected = isSelected },
                                    shape = CircleShape,
                                    color = if (isSelected) {
                                        BrowserTheme.colorScheme.surfaceContainerHigh
                                    } else {
                                        BrowserTheme.colorScheme.surfaceContainer
                                    },
                                    border = BorderStroke(
                                        1.dp,
                                        if (isSelected) browserAccentColor.copy(alpha = 0.55f) else cardBorder.copy(alpha = 0.6f),
                                    ),
                                ) {
                                    Row(
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .size(8.dp)
                                                .background(profileColor, CircleShape),
                                        )
                                        Text(
                                            text = "${profile.name} · $count",
                                            style = BrowserTheme.typography.labelMedium,
                                            color = if (isSelected) primaryTextColor else secondaryTextColor,
                                            fontWeight = if (isSelected) FontWeight.Medium else FontWeight.Normal,
                                        )
                                    }
                                }
                            }
                        }
                    }

                    // ── Empty State ─────────────────────────────────────────
                    if (visibleTabs.isEmpty()) {
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxWidth(),
                            contentAlignment = Alignment.Center,
                        ) {
                            Column(
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(14.dp),
                                modifier = Modifier.padding(32.dp),
                            ) {
                                Surface(
                                    shape = CircleShape,
                                    color = BrowserTheme.colorScheme.surfaceContainerHigh,
                                    modifier = Modifier.size(48.dp),
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Icon(
                                            Icons.Default.Language,
                                            contentDescription = null,
                                            tint = secondaryTextColor,
                                            modifier = Modifier.size(24.dp),
                                        )
                                    }
                                }
                                Text(
                                    text = if (searchQuery.isNotBlank()) "No tabs match your search" else "No open tabs",
                                    style = BrowserTheme.typography.titleMedium,
                                    fontWeight = FontWeight.Medium,
                                    color = primaryTextColor,
                                )
                                Text(
                                    text = if (searchQuery.isNotBlank()) {
                                        "Try a different search"
                                    } else {
                                        "Open a new tab to browse the web"
                                    },
                                    style = BrowserTheme.typography.bodySmall,
                                    color = secondaryTextColor,
                                )
                                if (searchQuery.isBlank()) {
                                    Surface(
                                        onClick = { onNewTab(filterSpaceId ?: selectedProfileId) },
                                        shape = BrowserTheme.shapes.small,
                                        color = browserAccentColor,
                                        modifier = Modifier.heightIn(min = 48.dp),
                                    ) {
                                        Row(
                                            modifier = Modifier.padding(horizontal = 18.dp, vertical = 10.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        ) {
                                            Icon(Icons.Default.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                                            Text("Open new tab", fontWeight = FontWeight.Medium)
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        // ── Tab cards ───────────────────────────────────────
                        LazyVerticalGrid(
                            columns = GridCells.Adaptive(minSize = 280.dp),
                            modifier = Modifier.weight(1f),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                            contentPadding = PaddingValues(top = 4.dp, bottom = 96.dp),
                        ) {
                            gridItems(visibleTabs, key = { it.id }) { tab ->
                                val isActive = tab.id == activeTabId

                                val tabHost = remember(tab.url) {
                                    try {
                                        java.net.URI(tab.url).host?.removePrefix("www.").orEmpty()
                                    } catch (_: Exception) {
                                        ""
                                    }.ifBlank {
                                        tab.url.takeUnless { it == "about:blank" || it.isBlank() }
                                            ?.removePrefix("https://")
                                            ?.removePrefix("http://")
                                            ?.substringBefore("/")
                                            .orEmpty()
                                            .ifBlank { "New tab" }
                                    }
                                }

                                val tabSpace = profiles.firstOrNull { it.id == tab.spaceId }
                                val tabSpaceColor = tabSpace?.accent?.let {
                                    try { Color(android.graphics.Color.parseColor(it)) } catch (_: Exception) { browserAccentColor }
                                } ?: browserAccentColor

                                val dismissState = rememberDismissState(
                                    confirmStateChange = { value ->
                                        if (
                                            value == DismissValue.DismissedToStart ||
                                            value == DismissValue.DismissedToEnd
                                        ) {
                                            onClose(tab.id)
                                            true
                                        } else {
                                            false
                                        }
                                    },
                                )
                                SwipeToDismiss(
                                    state = dismissState,
                                    directions = setOf(DismissDirection.EndToStart, DismissDirection.StartToEnd),
                                    background = {
                                        Surface(
                                            color = BrowserTheme.colorScheme.errorContainer,
                                            shape = BrowserTheme.shapes.small,
                                            modifier = Modifier.fillMaxSize(),
                                        ) {
                                            Box(
                                                contentAlignment = Alignment.CenterEnd,
                                                modifier = Modifier.padding(end = 20.dp),
                                            ) {
                                                Icon(
                                                    Icons.Default.Close,
                                                    "Close tab",
                                                    tint = BrowserTheme.colorScheme.onErrorContainer,
                                                )
                                            }
                                        }
                                    },
                                    dismissContent = {
                                    // Tab card
                                    Surface(
                                        onClick = { onSelect(tab.id) },
                                        shape = BrowserTheme.shapes.small,
                                        color = if (isActive) {
                                            BrowserTheme.colorScheme.surfaceContainerHigh
                                        } else {
                                            cardBg
                                        },
                                        border = BorderStroke(
                                            width = 1.dp,
                                            color = if (isActive) browserAccentColor else cardBorder,
                                        ),
                                        shadowElevation = 0.dp,
                                        modifier = Modifier
                                            .fillMaxSize()
                                            .testTag("tab-card-${tab.id}")
                                            .semantics { selected = isActive },
                                    ) {
                                        Column(
                                            modifier = Modifier.fillMaxSize(),
                                        ) {
                                            // Tab title and close action
                                            Row(
                                                verticalAlignment = Alignment.CenterVertically,
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .background(
                                                        BrowserTheme.colorScheme.surfaceContainerHigh
                                                    )
                                                    .padding(horizontal = 10.dp, vertical = 7.dp),
                                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                            ) {
                                                Icon(
                                                    imageVector = Icons.Default.Language,
                                                    contentDescription = null,
                                                    tint = secondaryTextColor,
                                                    modifier = Modifier.size(15.dp),
                                                )

                                                Text(
                                                    text = tab.title?.takeIf { it.isNotBlank() } ?: tabHost,
                                                    style = BrowserTheme.typography.labelMedium,
                                                    fontWeight = if (isActive) FontWeight.Medium else FontWeight.Normal,
                                                    color = primaryTextColor,
                                                    maxLines = 2,
                                                    overflow = TextOverflow.Ellipsis,
                                                    modifier = Modifier.weight(1f),
                                                )

                                                IconButton(
                                                    onClick = { onClose(tab.id) },
                                                    modifier = Modifier.size(48.dp),
                                                ) {
                                                    Icon(
                                                        Icons.Default.Close,
                                                        contentDescription = "Close ${tab.title?.takeIf(String::isNotBlank) ?: tabHost} tab",
                                                        tint = secondaryTextColor,
                                                        modifier = Modifier.size(14.dp),
                                                    )
                                                }
                                            }

                                            // Keep the card compact and metadata-only until real tab thumbnails exist.
                                            Box(
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .height(140.dp)
                                                    .background(previewSurfaceColor)
                                                    .padding(horizontal = 12.dp),
                                            ) {
                                                Row(
                                                    modifier = Modifier.fillMaxSize(),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                                ) {
                                                    Surface(
                                                        shape = CircleShape,
                                                        color = BrowserTheme.colorScheme.surfaceContainerHigh,
                                                        modifier = Modifier.size(48.dp),
                                                    ) {
                                                        Box(contentAlignment = Alignment.Center) {
                                                            Icon(
                                                                Icons.Default.Language,
                                                                contentDescription = null,
                                                                tint = secondaryTextColor,
                                                                modifier = Modifier.size(18.dp),
                                                            )
                                                        }
                                                    }
                                                    Column(modifier = Modifier.weight(1f)) {
                                                        Text(
                                                            text = tabHost,
                                                            style = BrowserTheme.typography.bodyMedium,
                                                            color = primaryTextColor,
                                                            maxLines = 2,
                                                            overflow = TextOverflow.Ellipsis,
                                                        )
                                                        Text(
                                                            text = tab.url,
                                                            style = BrowserTheme.typography.labelSmall,
                                                            color = secondaryTextColor,
                                                            maxLines = 1,
                                                            overflow = TextOverflow.Ellipsis,
                                                        )
                                                        if (tab.isLoading) {
                                                            LinearProgressIndicator(
                                                                progress = { (tab.progress / 100f).coerceIn(0f, 1f) },
                                                                modifier = Modifier
                                                                    .fillMaxWidth()
                                                                    .padding(top = 5.dp)
                                                                    .height(2.dp),
                                                                color = browserAccentColor,
                                                            )
                                                        }
                                                    }
                                                }
                                            }

                                            Row(
                                                modifier = Modifier
                                                    .fillMaxWidth()
                                                    .padding(horizontal = 12.dp, vertical = 4.dp),
                                                verticalAlignment = Alignment.CenterVertically,
                                                horizontalArrangement = Arrangement.End,
                                            ) {
                                                if (tabSpace != null) {
                                                    Row(
                                                        verticalAlignment = Alignment.CenterVertically,
                                                        horizontalArrangement = Arrangement.spacedBy(3.dp),
                                                    ) {
                                                        Box(
                                                            modifier = Modifier
                                                                .size(6.dp)
                                                                .background(tabSpaceColor, CircleShape),
                                                        )
                                                        Text(
                                                            text = tabSpace.name,
                                                            style = BrowserTheme.typography.labelSmall,
                                                            color = secondaryTextColor,
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                )
                            }
                        }
                    }
                }

                Row(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(bottom = 16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    ExtendedFloatingActionButton(
                        onClick = { onNewTab(filterSpaceId ?: selectedProfileId) },
                        icon = { Icon(Icons.Default.Add, contentDescription = null) },
                        text = { Text("New tab") },
                        backgroundColor = browserAccentColor,
                    )
                    IconButton(onClick = onOpenBrowserMenu) {
                        Icon(Icons.Default.MoreVert, contentDescription = "Browser menu")
                    }
                }
            }
        }
    }

    // Close all confirmation dialog
    if (showCloseAllConfirm) {
        AlertDialog(
            onDismissRequest = { showCloseAllConfirm = false },
            title = { Text("Close open tabs?") },
            text = { Text("This will close all ${visibleTabs.size} open tabs.") },
            confirmButton = {
                TextButton(
                    onClick = {
                        onCloseAll(filterSpaceId)
                        showCloseAllConfirm = false
                    },
                    colors = androidx.compose.material.ButtonDefaults.textButtonColors(
                        contentColor = BrowserTheme.colorScheme.error,
                    ),
                ) {
                    Text("Close all")
                }
            },
            dismissButton = {
                TextButton(onClick = { showCloseAllConfirm = false }) {
                    Text("Cancel")
                }
            },
        )
    }
}

// ── Horizontal Desktop/Tablet-Style Tab Strip ──────────────────────────────
@Composable
private fun BrowserTabStrip(
    tabs: List<TabState>,
    activeTabId: String?,
    browserAccentColor: Color,
    onSelectTab: (String) -> Unit,
    onCloseTab: (String) -> Unit,
    onNewTab: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        color = BrowserTheme.colorScheme.surface,
        border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
        modifier = modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            tabs.forEach { tab ->
                val isActive = tab.id == activeTabId
                val tabHost = remember(tab.url) {
                    try {
                        java.net.URI(tab.url).host?.removePrefix("www.").orEmpty()
                    } catch (_: Exception) {
                        ""
                    }.ifBlank {
                        tab.url.takeUnless { it == "about:blank" || it.isBlank() }
                            ?.removePrefix("https://")
                            ?.removePrefix("http://")
                            ?.substringBefore("/")
                            .orEmpty()
                            .ifBlank { "New tab" }
                    }
                }

                Surface(
                    onClick = { onSelectTab(tab.id) },
                    shape = BrowserTheme.shapes.small,
                    color = if (isActive) {
                        BrowserTheme.colorScheme.surfaceContainerHigh
                    } else BrowserTheme.colorScheme.surface,
                    border = BorderStroke(1.dp, Color.Transparent),
                    modifier = Modifier
                        .widthIn(min = 144.dp, max = 220.dp)
                        .height(52.dp)
                        .semantics { selected = isActive },
                ) {
                    Column(modifier = Modifier.fillMaxSize()) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .weight(1f)
                                .padding(start = 10.dp, end = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Default.Language,
                                contentDescription = null,
                                tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = tab.title?.takeIf { it.isNotBlank() } ?: tabHost,
                                style = BrowserTheme.typography.labelMedium,
                                fontWeight = if (isActive) FontWeight.Medium else FontWeight.Normal,
                                color = if (isActive) {
                                    BrowserTheme.colorScheme.onSurface
                                } else {
                                    BrowserTheme.colorScheme.onSurfaceVariant
                                },
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            IconButton(
                                onClick = { onCloseTab(tab.id) },
                                modifier = Modifier.size(48.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Default.Close,
                                    contentDescription = "Close ${tab.title?.takeIf(String::isNotBlank) ?: tabHost} tab",
                                    tint = BrowserTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                        }
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(2.dp)
                                .background(if (isActive) browserAccentColor else Color.Transparent),
                        )
                    }
                }
            }

            Surface(
                onClick = onNewTab,
                shape = BrowserTheme.shapes.small,
                color = BrowserTheme.colorScheme.surfaceContainerLow,
                border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
                modifier = Modifier.size(48.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        imageVector = Icons.Default.Add,
                        contentDescription = "New tab",
                        tint = BrowserTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }
    }
}




@Composable
private fun ExtensionsDialog(
    state: ExtensionManagerState,
    isImporting: Boolean,
    firefoxAddonsState: FirefoxAddonsCatalogState,
    onDismiss: () -> Unit,
    onRefresh: () -> Unit,
    onInstall: () -> Unit,
    onSearchFirefoxAddons: (String) -> Unit,
    onInstallFirefoxAddon: (FirefoxAddon) -> Unit,
    onEnable: (ExtensionId) -> Unit,
    onDisable: (ExtensionId) -> Unit,
    onRemove: (ExtensionId) -> Unit,
) {
    var pendingRemoval by remember { mutableStateOf<ExtensionId?>(null) }
    var firefoxAddonsQuery by rememberSaveable { mutableStateOf("") }
    val isBusy = state.isBusy || isImporting
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Extensions") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 440.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                Text(
                    "Search Mozilla's Firefox Add-ons catalog to install signed extensions, or install an XPI file. FetchX asks before granting requested permissions; private-browsing access is never granted. uBlock Origin is bundled with FetchX and installed automatically when the browser starts.",
                    style = BrowserTheme.typography.bodySmall,
                    modifier = Modifier.padding(bottom = 8.dp),
                )
                Text(
                    "Firefox Add-ons",
                    style = BrowserTheme.typography.titleSmall,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedTextField(
                        value = firefoxAddonsQuery,
                        onValueChange = { firefoxAddonsQuery = it },
                        label = { Text("Search add-ons") },
                        singleLine = true,
                        enabled = !isBusy && !firefoxAddonsState.isLoading,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(
                        onClick = { onSearchFirefoxAddons(firefoxAddonsQuery) },
                        enabled = !isBusy && !firefoxAddonsState.isLoading,
                    ) {
                        Text(if (firefoxAddonsState.isLoading) "Searching..." else "Search")
                    }
                }
                firefoxAddonsState.error?.let { error ->
                    Text(
                        text = error,
                        color = BrowserTheme.colorScheme.error,
                        style = BrowserTheme.typography.bodySmall,
                        modifier = Modifier.padding(vertical = 4.dp),
                    )
                }
                if (
                    !firefoxAddonsState.isLoading &&
                    firefoxAddonsState.error == null &&
                    firefoxAddonsState.query.isNotBlank() &&
                    firefoxAddonsState.results.isEmpty()
                ) {
                    Text("No compatible add-ons found.", style = BrowserTheme.typography.bodySmall)
                }
                firefoxAddonsState.results.forEach { addon ->
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = addon.name,
                                style = BrowserTheme.typography.titleSmall,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "Version ${addon.version}",
                                style = BrowserTheme.typography.bodySmall,
                                color = BrowserTheme.colorScheme.onSurfaceVariant,
                            )
                            if (addon.summary.isNotBlank()) {
                                Text(
                                    text = addon.summary,
                                    style = BrowserTheme.typography.bodySmall,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        TextButton(
                            onClick = { onInstallFirefoxAddon(addon) },
                            enabled = !isBusy &&
                                !firefoxAddonsState.isLoading &&
                                state.extensions.none { it.id.value == addon.id },
                        ) {
                            Text(if (state.extensions.any { it.id.value == addon.id }) "Installed" else "Install")
                        }
                    }
                    HorizontalDivider()
                }
                when {
                    state.isLoading -> Text("Loading installed extensions\u2026")
                    state.extensions.isEmpty() -> Text("No installed extensions.")
                }
                state.error?.let { error ->
                    Text(
                        text = error,
                        color = BrowserTheme.colorScheme.error,
                        style = BrowserTheme.typography.bodySmall,
                        modifier = Modifier.padding(vertical = 8.dp),
                    )
                }
                state.extensions.forEach { extension ->
                    Column(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
                        Text(
                            text = extension.metadata.name,
                            style = BrowserTheme.typography.titleSmall,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = "Version ${extension.metadata.version} \u00b7 ${extension.state.name.lowercase()}",
                            style = BrowserTheme.typography.bodySmall,
                            color = BrowserTheme.colorScheme.onSurfaceVariant,
                        )
                        if (extension.requestedPermissions.isNotEmpty()) {
                            Text(
                                text = if (extension.id.value == UBLOCK_ORIGIN_EXTENSION_ID) {
                                    "Permissions approved for the bundled official ad blocker."
                                } else {
                                    "${extension.requestedPermissions.size} permission request(s) are not granted by FetchX."
                                },
                                style = BrowserTheme.typography.bodySmall,
                            )
                        }
                        if (extension.id.value == UBLOCK_ORIGIN_EXTENSION_ID) {
                            Text(
                                "Manage this extension in Ad blocking settings.",
                                style = BrowserTheme.typography.bodySmall,
                            )
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Switch(
                                checked = extension.state == ExtensionState.ENABLED,
                                onCheckedChange = { enabled ->
                                    if (enabled) onEnable(extension.id) else onDisable(extension.id)
                                },
                                enabled = extension.id.value != UBLOCK_ORIGIN_EXTENSION_ID &&
                                    !isBusy && extension.state in setOf(
                                        ExtensionState.ENABLED,
                                        ExtensionState.DISABLED,
                                        ExtensionState.INSTALLED,
                                    ),
                            )
                            Text(if (extension.state == ExtensionState.ENABLED) "Enabled" else "Disabled")
                            if (extension.source == ExtensionSource.BUILT_IN) {
                                Text(
                                    text = " \u00b7 Built in",
                                    style = BrowserTheme.typography.bodySmall,
                                    color = BrowserTheme.colorScheme.onSurfaceVariant,
                                )
                            } else {
                                TextButton(
                                    onClick = { pendingRemoval = extension.id },
                                    enabled = !isBusy,
                                ) {
                                    Text("Remove")
                                }
                            }
                        }
                    }
                    HorizontalDivider()
                }
            }
        },
        confirmButton = {
            TextButton(
                onClick = onInstall,
                enabled = !isBusy,
            ) {
                Text(
                    when {
                        isImporting -> "Reading\u2026"
                        state.operationState == ExtensionState.INSTALLING -> "Installing\u2026"
                        else -> "Install from file"
                    },
                )
            }
        },
        dismissButton = {
            Row {
                TextButton(onClick = onRefresh, enabled = !isBusy) { Text("Refresh") }
                TextButton(onClick = onDismiss) { Text("Close") }
            }
        },
    )
    pendingRemoval?.let { id ->
        val extension = state.extensions.find { it.id == id }
        if (extension != null) {
            AlertDialog(
                onDismissRequest = { pendingRemoval = null },
                title = { Text("Remove ${extension.metadata.name}?") },
                text = {
                    Text("GeckoView will uninstall this extension and delete its extension data.")
                },
                confirmButton = {
                    TextButton(
                        onClick = {
                            pendingRemoval = null
                            onRemove(id)
                        },
                        enabled = !isBusy,
                    ) {
                        Text("Remove")
                    }
                },
                dismissButton = {
                    TextButton(onClick = { pendingRemoval = null }) { Text("Cancel") }
                },
            )
        } else {
            pendingRemoval = null
        }
    }
}

@Composable
private fun ExtensionPermissionDialog(
    request: ExtensionInstallPermissionRequest,
    onResolve: (Boolean) -> Unit,
) {
    AlertDialog(
        onDismissRequest = { onResolve(false) },
        title = { Text("Review extension permissions") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 440.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                Text("${request.name} (${request.extensionId}) wants access to:")
                (request.permissions.map { "Permission: $it" } +
                    request.origins.map { "Site access: $it" } +
                    request.dataCollectionPermissions.map { "Data collection: $it" }).forEach { item ->
                    Text("- $item", style = BrowserTheme.typography.bodySmall)
                }
                Text(
                    "Approving grants these requested permissions and allows the listed data collection. Access to private browsing remains off.",
                    style = BrowserTheme.typography.bodySmall,
                    modifier = Modifier.padding(top = 8.dp),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onResolve(true) }) { Text("Approve & install") }
        },
        dismissButton = {
            TextButton(onClick = { onResolve(false) }) { Text("Cancel") }
        },
    )
}

@Composable
private fun ProfileSwitcherDialog(
    profiles: List<BrowserProfile>,
    selectedProfileId: String,
    onSelect: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Profiles") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 280.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                profiles.forEach { profile ->
                    val isSelected = profile.id == selectedProfileId
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .clickable { onSelect(profile.id) }
                            .semantics { selected = isSelected }
                            .padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Surface(
                            color = BrowserTheme.colorScheme.primaryContainer,
                            shape = BrowserTheme.shapes.small,
                            modifier = Modifier.size(32.dp),
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Text(
                                    text = profile.name.firstOrNull()?.uppercase() ?: "P",
                                    style = BrowserTheme.typography.labelLarge,
                                )
                            }
                        }
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .padding(start = 12.dp),
                        ) {
                            Text(profile.name)
                            Text(
                                text = profile.description,
                                style = BrowserTheme.typography.bodySmall,
                                color = BrowserTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (isSelected) {
                            Text(
                                text = "Active",
                                style = BrowserTheme.typography.labelMedium,
                                color = BrowserTheme.colorScheme.primary,
                            )
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Done") }
        },
    )
}

@Composable
private fun BrowserSettingsDialog(
    searchEngine: SearchEngine,
    searchSuggestionsEnabled: Boolean,
    profileName: String,
    versionName: String,
    onSearchSuggestionsChanged: (Boolean) -> Unit,
    onDismiss: () -> Unit,
    onOpenSearchEngine: () -> Unit,
    onOpenThemePicker: () -> Unit,
    onOpenAdBlocking: () -> Unit,
    onOpenPrivacy: () -> Unit,
    onOpenTrackingProtection: () -> Unit,
    onOpenHistory: () -> Unit,
    onOpenTabs: () -> Unit,
    onOpenSpaces: () -> Unit,
    onOpenDownloads: () -> Unit,
    onOpenUpdates: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 12.dp, vertical = 24.dp)
                .widthIn(max = 640.dp),
            shape = BrowserTheme.shapes.extraLarge,
            color = BrowserTheme.colorScheme.surface,
            contentColor = BrowserTheme.colorScheme.onSurface,
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .windowInsetsPadding(WindowInsets.safeDrawing),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 24.dp, end = 12.dp, top = 12.dp, bottom = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "Settings",
                        style = BrowserTheme.typography.headlineSmall,
                        modifier = Modifier.weight(1f),
                    )
                    IconButton(onClick = onDismiss) {
                        Icon(Icons.Default.Close, contentDescription = "Close settings")
                    }
                }
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    SettingsSection("Appearance") {
                        SettingsActionRow(
                            title = "Theme & appearance",
                            subtitle = "Follows Android light/dark mode; choose accent color",
                            onClick = onOpenThemePicker,
                        )
                    }
                    SettingsSection("Browser") {
                        SettingsActionRow(
                            title = "Search engine",
                            subtitle = searchEngine.displayName,
                            onClick = onOpenSearchEngine,
                        )
                        SettingToggleRow(
                            title = "Search suggestions",
                            checked = searchSuggestionsEnabled,
                            onCheckedChange = onSearchSuggestionsChanged,
                        )
                        SettingsActionRow(
                            title = "Downloads",
                            subtitle = "View downloads",
                            onClick = onOpenDownloads,
                        )
                    }
                    SettingsSection("Privacy & Security") {
                        SettingsActionRow(
                            title = "Ad blocking",
                            subtitle = "Manage GeckoView protection and uBlock Origin",
                            onClick = onOpenAdBlocking,
                        )
                        SettingsActionRow(
                            title = "Tracking protection",
                            subtitle = "View and control protection for all tabs",
                            onClick = onOpenTrackingProtection,
                        )
                        SettingsActionRow(
                            title = "Privacy controls",
                            subtitle = "Browser-wide protections and HTTPS-only mode",
                            onClick = onOpenPrivacy,
                        )
                        SettingsActionRow(
                            title = "Clear browsing history",
                            subtitle = "Review and clear history",
                            onClick = onOpenHistory,
                        )
                    }
                    SettingsSection("Tabs") {
                        SettingsActionRow(
                            title = "Tab overview",
                            subtitle = "Switch or close tabs",
                            onClick = onOpenTabs,
                        )
                        SettingsActionRow(
                            title = "Spaces & profiles",
                            subtitle = "Current profile: $profileName",
                            onClick = onOpenSpaces,
                        )
                    }
                    SettingsSection("About") {
                        SettingsActionRow(
                            title = "FetchX",
                            subtitle = "Version $versionName · Check for updates",
                            onClick = onOpenUpdates,
                        )
                    }
                }
                TextButton(
                    onClick = onDismiss,
                    modifier = Modifier
                        .align(Alignment.End)
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                ) {
                    Text("Done")
                }
            }
        }
    }
}

@Composable
private fun BrowserUpdatesDialog(
    versionName: String,
    onDismiss: () -> Unit,
    onCheckForUpdates: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Browser updates") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("FetchX version $versionName")
                Text(
                    "yt-dlp runs in FetchX's Rust core. FFmpeg and FFprobe provide media " +
                        "post-processing in builds that include the media tools.",
                    style = BrowserTheme.typography.bodyMedium,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onCheckForUpdates) { Text("Check for updates") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Close") }
        },
    )
}

@Composable
private fun SettingToggleRow(
    title: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = title,
            modifier = Modifier.weight(1f),
        )
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            modifier = Modifier.semantics {
                contentDescription = title
                stateDescription = if (checked) "On" else "Off"
            },
        )
    }
}

@Composable
private fun SettingsSection(
    title: String,
    content: @Composable () -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Text(
            text = title,
            style = BrowserTheme.typography.titleSmall,
            color = BrowserTheme.colorScheme.primary,
            modifier = Modifier.padding(top = 16.dp, bottom = 4.dp),
        )
        HorizontalDivider(color = BrowserTheme.colorScheme.outlineVariant)
        content()
    }
}

@Composable
private fun SettingsActionRow(
    title: String,
    subtitle: String,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        color = BrowserTheme.colorScheme.surface,
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp),
    ) {
        Column(
            modifier = Modifier.padding(vertical = 8.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Text(title, style = BrowserTheme.typography.bodyLarge)
            Text(
                subtitle,
                style = BrowserTheme.typography.bodySmall,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun AdBlockingSettingsDialog(
    settings: PrivacySettings,
    extensionManagerState: ExtensionManagerState,
    onGeckoTrackingProtectionChange: (Boolean) -> Unit,
    onUBlockOriginChange: (Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val uBlock = extensionManagerState.extensions.firstOrNull {
        it.id.value == UBLOCK_ORIGIN_EXTENSION_ID
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Ad blocking") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 360.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                Text(
                    "These controls are independent. uBlock Origin is bundled with FetchX and installed automatically when the browser starts.",
                    style = BrowserTheme.typography.bodySmall,
                    modifier = Modifier.padding(bottom = 8.dp),
                )
                PrivacySwitchRow(
                    title = "GeckoView Tracking Protection",
                    description = "Control GeckoView's built-in ad, analytics, and social protections.",
                    checked = settings.geckoTrackingProtectionEnabled,
                    onCheckedChange = onGeckoTrackingProtectionChange,
                )
                if (uBlock != null) {
                    PrivacySwitchRow(
                        title = "uBlock Origin",
                        description = when (uBlock.state) {
                            ExtensionState.ENABLED -> "Bundled extension is installed and enabled."
                            ExtensionState.DISABLED, ExtensionState.INSTALLED ->
                                "Bundled extension is installed and disabled."
                            else -> "Bundled extension state: ${uBlock.state.name.lowercase()}."
                        },
                        checked = uBlock.state in setOf(
                            ExtensionState.ENABLED,
                            ExtensionState.DISABLING,
                        ),
                        enabled = !extensionManagerState.isBusy &&
                            uBlock.state in setOf(
                                ExtensionState.ENABLED,
                                ExtensionState.DISABLED,
                                ExtensionState.INSTALLED,
                            ),
                        onCheckedChange = onUBlockOriginChange,
                    )
                } else {
                    Text(
                        if (extensionManagerState.isLoading) {
                            "Bundled uBlock Origin is being installed or loaded."
                        } else {
                            "Bundled uBlock Origin is not available."
                        },
                        style = BrowserTheme.typography.bodyMedium,
                        color = if (extensionManagerState.error != null) {
                            BrowserTheme.colorScheme.error
                        } else {
                            BrowserTheme.colorScheme.onSurfaceVariant
                        },
                        modifier = Modifier.padding(vertical = 8.dp),
                    )
                }
                extensionManagerState.error?.let { error ->
                    Text(
                        error,
                        style = BrowserTheme.typography.bodySmall,
                        color = BrowserTheme.colorScheme.error,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Done") }
        },
    )
}

@Composable
private fun PrivacySettingsDialog(
    settings: PrivacySettings,
    onFingerprintingProtectionChange: (Boolean) -> Unit,
    onCryptominingProtectionChange: (Boolean) -> Unit,
    onThirdPartyCookieIsolationChange: (Boolean) -> Unit,
    onHttpsOnlyChange: (Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Privacy controls") },
        text = {
            Column(
                modifier = Modifier
                    .heightIn(max = 420.dp)
                    .verticalScroll(rememberScrollState()),
            ) {
                Text(
                    "These browser-wide privacy settings apply to all tabs. Reload open pages after changing them.",
                    style = BrowserTheme.typography.bodySmall,
                    modifier = Modifier.padding(bottom = 8.dp),
                )
                PrivacySwitchRow(
                    title = "Fingerprinting protection",
                    description = "Enable GeckoView fingerprinting protections and block known fingerprinting trackers.",
                    checked = settings.fingerprintingProtectionEnabled,
                    onCheckedChange = onFingerprintingProtectionChange,
                )
                PrivacySwitchRow(
                    title = "Cryptomining protection",
                    description = "Block known cryptomining resources identified by GeckoView.",
                    checked = settings.cryptominingProtectionEnabled,
                    onCheckedChange = onCryptominingProtectionChange,
                )
                PrivacySwitchRow(
                    title = "Third-party cookie isolation",
                    description = "Partition third-party cookies by top-level site. Turning this off accepts all cookies and site data.",
                    checked = settings.thirdPartyCookieIsolationEnabled,
                    onCheckedChange = onThirdPartyCookieIsolationChange,
                )
                PrivacySwitchRow(
                    title = "HTTPS-only mode",
                    description = "Use GeckoView HTTPS-Only mode. HTTP-only sites may not load.",
                    checked = settings.httpsOnlyEnabled,
                    onCheckedChange = onHttpsOnlyChange,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Done") }
        },
    )
}

@Composable
private fun PrivacySwitchRow(
    title: String,
    description: String,
    checked: Boolean,
    enabled: Boolean = true,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 6.dp),
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
            Text(title, style = BrowserTheme.typography.bodyMedium)
            Text(
                description,
                style = BrowserTheme.typography.bodySmall,
                color = BrowserTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            enabled = enabled,
        )
    }
}

/** Returns true for URLs that point directly to a media file and can be
 * downloaded without yt-dlp format extraction.
 */
private fun isDirectMediaUrl(url: String): Boolean = BrowserViewModel.isDirectMediaUrl(url)

@Composable
private fun VideoDownloadBanner(
    video: DetectedVideo,
    extraCount: Int,
    onDownload: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        shape = BrowserTheme.shapes.small,
        color = BrowserTheme.colorScheme.secondaryContainer,
        border = BorderStroke(1.dp, BrowserTheme.colorScheme.outlineVariant),
        modifier = modifier.fillMaxWidth(),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
        ) {
            // Video icon in accent circle
            Surface(
                shape = BrowserTheme.shapes.small,
                color = BrowserTheme.colorScheme.primary.copy(alpha = 0.15f),
                modifier = Modifier.size(40.dp),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        Icons.Default.OndemandVideo,
                        contentDescription = null,
                        tint = BrowserTheme.colorScheme.primary,
                        modifier = Modifier.size(22.dp),
                    )
                }
            }
            Spacer(Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    "Video detected",
                    style = BrowserTheme.typography.labelMedium.copy(
                        fontWeight = FontWeight.Medium,
                    ),
                    color = BrowserTheme.colorScheme.onSecondaryContainer,
                )
                Text(
                    video.suggestedFilename,
                    style = BrowserTheme.typography.bodySmall,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    color = BrowserTheme.colorScheme.onSecondaryContainer,
                )
                if (extraCount > 0) {
                    Text(
                        "+$extraCount more",
                        style = BrowserTheme.typography.labelSmall,
                        color = BrowserTheme.colorScheme.onSecondaryContainer,
                    )
                }
            }
            Spacer(Modifier.width(8.dp))
            // Download pill button
            Surface(
                onClick = onDownload,
                shape = BrowserTheme.shapes.small,
                color = BrowserTheme.colorScheme.primary,
            ) {
                Text(
                    "Download",
                    style = BrowserTheme.typography.labelMedium.copy(
                        fontWeight = FontWeight.Medium,
                    ),
                    color = BrowserTheme.colorScheme.onPrimary,
                    modifier = Modifier
                        .heightIn(min = 48.dp)
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                )
            }
            Spacer(Modifier.width(6.dp))
            IconButton(
                onClick = onDismiss,
                modifier = Modifier.size(48.dp),
            ) {
                Icon(
                    Icons.Default.Close,
                    contentDescription = "Dismiss video download banner",
                    tint = BrowserTheme.colorScheme.onSecondaryContainer,
                )
            }
        }
    }
}
