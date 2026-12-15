package dev.fetchx.downloads.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Cancel
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.CloudUpload
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.PauseCircle
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Publish
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.Sync
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.fetchx.core.download.DownloadItem
import dev.fetchx.core.download.DownloadPriority
import dev.fetchx.core.download.DownloadState
import dev.fetchx.core.download.TorrentDownloadMetadata
import dev.fetchx.core.download.TorrentMetadata
import dev.fetchx.core.download.TorrentTelemetry

/**
 * A single row in the downloads list.
 * Displays filename, progress, speed, ETA, engine, priority, and contextual action buttons.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DownloadItemRow(
    item: DownloadItem,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onCancel: () -> Unit,
    onRemove: () -> Unit,
    onRetry: () -> Unit,
    onMoveUpInQueue: () -> Unit,
    onMoveDownInQueue: () -> Unit,
    torrentTelemetry: TorrentTelemetry? = null,
    torrentMetadata: TorrentDownloadMetadata? = null,
    aria2NativeRestart: Aria2NativeRestartUiState? = null,
    suggestedNativeRestartDestination: String? = null,
    onRestartAria2WithNative: (String, String, Boolean) -> Unit = { _, _, _ -> },
    suggestedNativeTorrentRestartDestination: String? = null,
    onRestartAria2TorrentWithNative: (String, String, Boolean) -> Unit = { _, _, _ -> },
    onRestartAria2TorrentFileWithNative: (String, String, List<Int>, Boolean, Boolean) -> Unit =
        { _, _, _, _, _ -> },
    onChooseAria2TorrentFile: (((String, TorrentMetadata) -> Unit) -> Unit) = {},
    onPrepareAria2NativeRestart: () -> Unit = {},
    onTorrentFileSelected: (Int, Boolean) -> Unit = { _, _ -> },
    onTorrentSelectionAll: (Boolean) -> Unit = {},
    onTorrentDirectorySelected: (String, Boolean) -> Unit = { _, _ -> },
    onSelectTorrentFiles: (List<Int>) -> Unit = {},
    onStopSeeding: () -> Unit = {},
    onPlayFile: (() -> Unit)? = null,
    onOpenDetail: (() -> Unit)? = null,
    onUpdateUrl: ((String, String) -> Unit)? = null,
    onVerifyChecksum: (suspend () -> String)? = null,
    onShare: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    var showNativeRestartDialog by remember(item.id) { mutableStateOf(false) }
    var currentSourceUrl by remember(item.id) { mutableStateOf(item.url) }
    var newDestination by remember(item.id) {
        mutableStateOf(suggestedNativeRestartDestination.orEmpty())
    }
    var confirmedDirectFile by remember(item.id) { mutableStateOf(false) }
    var showNativeTorrentRestartDialog by remember(item.id) { mutableStateOf(false) }
    var currentMagnetUri by remember(item.id) { mutableStateOf("") }
    var newTorrentDestination by remember(item.id) {
        mutableStateOf(suggestedNativeTorrentRestartDestination.orEmpty())
    }
    var confirmedCurrentMagnet by remember(item.id) { mutableStateOf(false) }
    var restartFromTorrentFile by remember(item.id) { mutableStateOf(false) }
    var currentTorrentPath by remember(item.id) { mutableStateOf("") }
    var currentTorrentMetadata by remember(item.id) { mutableStateOf<TorrentMetadata?>(null) }
    var selectedRestartTorrentFiles by remember(item.id) { mutableStateOf<Set<Int>>(emptySet()) }
    var confirmedRestartTorrentSelection by remember(item.id) { mutableStateOf(false) }
    val legacyAria2Unavailable =
        item.engine.equals("aria2", ignoreCase = true) && item.state !is DownloadState.Completed
    var showUpdateUrlDialog by remember(item.id) { mutableStateOf(false) }
    var urlDraft by remember(item.id) { mutableStateOf("") }

    val stateColor = when (item.state) {
        is DownloadState.Active, is DownloadState.MetadataAcquiring, is DownloadState.Recovering ->
            MaterialTheme.colorScheme.primary
        is DownloadState.Completed, is DownloadState.Seeding, is DownloadState.Stopped ->
            MaterialTheme.colorScheme.tertiary
        is DownloadState.Failed ->
            MaterialTheme.colorScheme.error
        is DownloadState.Paused, is DownloadState.PublicationPending ->
            MaterialTheme.colorScheme.secondary
        else -> MaterialTheme.colorScheme.outlineVariant
    }

    Card(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp),
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
        border = BorderStroke(
            1.dp,
            MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.55f),
        ),
    ) {
        Column(modifier = Modifier.padding(14.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Surface(
                    modifier = Modifier.size(44.dp),
                    shape = RoundedCornerShape(14.dp),
                    color = stateColor.copy(alpha = 0.12f),
                ) {
                    Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = downloadStateIcon(item.state),
                            contentDescription = null,
                            tint = stateColor,
                        )
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Text(
                        text = item.fileName,
                        style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.Medium),
                        color = MaterialTheme.colorScheme.onSurface,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = item.engine,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        PriorityBadge(priority = item.priority)
                    }
                }
                DownloadStateBadge(item.state)
            }

            Spacer(modifier = Modifier.height(12.dp))

            Column(modifier = Modifier.fillMaxWidth()) {
                if (legacyAria2Unavailable) {
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = "Legacy aria2 job cannot resume because the external engine was removed.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                    if (canOfferNativeRestart(item)) {
                        TextButton(
                            onClick = {
                                onPrepareAria2NativeRestart()
                                currentSourceUrl = safeAria2SourceSuggestion(item.url)
                                newDestination = suggestedNativeRestartDestination.orEmpty()
                                confirmedDirectFile = false
                                showNativeRestartDialog = true
                            },
                        ) {
                            Text("Restart with native")
                        }
                    }
                    if (canOfferNativeTorrentRestart(item)) {
                        TextButton(
                            onClick = {
                                onPrepareAria2NativeRestart()
                                currentMagnetUri = ""
                                newTorrentDestination =
                                    suggestedNativeTorrentRestartDestination.orEmpty()
                                confirmedCurrentMagnet = false
                                showNativeTorrentRestartDialog = true
                            },
                        ) {
                            Text("Restart torrent with native")
                        }
                    }
                }
                when (val state = item.state) {
                    is DownloadState.Active -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        torrentTelemetry?.let { telemetry ->
                            TorrentTelemetryDetails(telemetry)
                        }

                        // Capture nullable properties as locals so the compiler can smart-cast them.
                        val totalBytes = state.totalBytes
                        val etaSeconds = state.etaSeconds
                        val remainingBytes = remainingDownloadBytes(
                            totalBytes = totalBytes,
                            downloadedBytes = state.downloadedBytes,
                        )

                        // Progress bar
                        val progress = if (totalBytes != null && totalBytes > 0) {
                            state.downloadedBytes.toFloat() / totalBytes.toFloat()
                        } else {
                            0f
                        }.coerceIn(0f, 1f)
                        if (totalBytes != null) {
                            LinearProgressIndicator(
                                progress = { progress },
                                modifier = Modifier.fillMaxWidth(),
                                color = MaterialTheme.colorScheme.primary,
                                trackColor = MaterialTheme.colorScheme.surfaceVariant,
                            )
                        } else {
                            LinearProgressIndicator(
                                modifier = Modifier.fillMaxWidth(),
                                color = MaterialTheme.colorScheme.primary,
                                trackColor = MaterialTheme.colorScheme.surfaceVariant,
                            )
                        }

                        Spacer(modifier = Modifier.height(4.dp))

                        // Percentage + size line
                        val sizeText = if (totalBytes != null && totalBytes > 0) {
                            "${(progress * 100).toInt()}% \u00b7 ${formatBytes(state.downloadedBytes)} / ${formatBytes(totalBytes)}"
                        } else {
                            "${formatBytes(state.downloadedBytes)} downloaded"
                        }
                        Text(
                            text = sizeText,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        remainingBytes?.let { bytes ->
                            Text(
                                text = "${formatBytes(bytes)} remaining",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }

                        Spacer(modifier = Modifier.height(4.dp))

                        // Keep transfer details separate from actions on narrow screens.
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                text = state.speedBytesPerSec
                                    .takeIf { it > 0L }
                                    ?.let(::formatSpeed)
                                    ?: "Measuring speed",
                                style = MaterialTheme.typography.labelMedium,
                            )
                            if (etaSeconds != null) {
                                Text(
                                    text = " \u2014 ${formatEta(etaSeconds)}",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }

                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            if (!item.engine.equals("yt_dlp", ignoreCase = true)) {
                                TextButton(onClick = onPause, enabled = !legacyAria2Unavailable) { Text("Pause") }
                            }
                            TextButton(onClick = onCancel, enabled = !legacyAria2Unavailable) { Text("Cancel") }
                        }
                    }

                    is DownloadState.Queued -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            if (onUpdateUrl != null && !item.engine.equals("aria2", ignoreCase = true)) {
                                TextButton(onClick = {
                                    urlDraft = item.url
                                    showUpdateUrlDialog = true
                                }) { Text("Update URL") }
                            }
                            TextButton(onClick = onMoveUpInQueue, enabled = !legacyAria2Unavailable) { Text("Move up") }
                            TextButton(onClick = onMoveDownInQueue, enabled = !legacyAria2Unavailable) { Text("Move down") }
                            TextButton(onClick = onCancel, enabled = !legacyAria2Unavailable) { Text("Cancel") }
                        }
                    }

                    is DownloadState.MetadataAcquiring -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        torrentMetadata?.metadata?.let { meta ->
                            Spacer(modifier = Modifier.height(4.dp))
                            Text(
                                text = "${meta.name} · ${formatBytes(torrentMetadata.selectedTotalBytes)} selected",
                                style = MaterialTheme.typography.labelMedium,
                            )
                        }
                        if (onOpenDetail != null) {
                            Spacer(modifier = Modifier.height(4.dp))
                            Text(
                                text = "Tap to select files",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.clickable(onClick = onOpenDetail),
                            )
                        }
                        TextButton(onClick = onCancel, enabled = !legacyAria2Unavailable) { Text("Cancel") }
                    }

                    is DownloadState.Recovering -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        TextButton(onClick = onCancel, enabled = !legacyAria2Unavailable) { Text("Cancel") }
                    }

                    is DownloadState.Seeding -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        torrentTelemetry?.let { telemetry ->
                            TorrentTelemetryDetails(telemetry)
                        }
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            if (!item.engine.equals("native_torrent", ignoreCase = true)) {
                                TextButton(onClick = onPause, enabled = !legacyAria2Unavailable) { Text("Pause") }
                            }
                            TextButton(onClick = onStopSeeding, enabled = !legacyAria2Unavailable) { Text("Stop seeding") }
                            if (!item.engine.equals("native_torrent", ignoreCase = true)) {
                                TextButton(onClick = onCancel, enabled = !legacyAria2Unavailable) { Text("Cancel") }
                            }
                        }
                    }

                    is DownloadState.Paused -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        val progress = state.totalBytes?.takeIf { it > 0L }?.let {
                            state.downloadedBytes.toFloat() / it.toFloat()
                        }
                        if (progress != null) {
                            LinearProgressIndicator(
                                progress = { progress.coerceIn(0f, 1f) },
                                modifier = Modifier.fillMaxWidth(),
                                color = MaterialTheme.colorScheme.primary,
                                trackColor = MaterialTheme.colorScheme.surfaceVariant,
                            )
                            Spacer(modifier = Modifier.height(4.dp))
                            Text(
                                text = "${formatBytes(state.downloadedBytes)} / ${formatBytes(state.totalBytes!!)}",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        } else if (state.downloadedBytes > 0L) {
                            Text(
                                text = "${formatBytes(state.downloadedBytes)} downloaded",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            if (onUpdateUrl != null && !item.engine.equals("aria2", ignoreCase = true)) {
                                TextButton(onClick = {
                                    urlDraft = item.url
                                    showUpdateUrlDialog = true
                                }) { Text("Update URL") }
                            }
                            TextButton(onClick = onResume, enabled = !legacyAria2Unavailable) { Text("Resume") }
                            TextButton(onClick = onCancel, enabled = !legacyAria2Unavailable) { Text("Cancel") }
                        }
                    }

                    is DownloadState.PublicationPending -> {
                        Spacer(modifier = Modifier.height(4.dp))
                        Text(
                            text = "Local download ready; public copy pending",
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.tertiary,
                        )
                        Text(
                            text = state.destinationPath,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            TextButton(onClick = onRetry, enabled = !legacyAria2Unavailable) { Text("Retry") }
                            TextButton(onClick = onRemove) { Text("Remove") }
                        }
                    }

                    is DownloadState.Completed -> {
                        Spacer(modifier = Modifier.height(4.dp))

                        // Show destination file name as a hint.
                        val destFileName = item.fileName.ifBlank { null }
                        if (destFileName != null) {
                            Text(
                                text = destFileName,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Spacer(modifier = Modifier.height(4.dp))
                        }

                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                text = "${formatBytes(state.totalBytes)} downloaded",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            onPlayFile?.let { playAction ->
                                IconButton(onClick = playAction) {
                                    Icon(
                                        Icons.Default.PlayArrow,
                                        contentDescription = "Play",
                                        tint = MaterialTheme.colorScheme.primary,
                                    )
                                }
                            }
                            TextButton(onClick = onRemove) { Text("Remove") }
                        }
                    }

                    is DownloadState.Failed -> {
                        Spacer(modifier = Modifier.height(4.dp))
                        Text(
                            text = sanitizeFailureReason(state.reason),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.error,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            if (state.retryable) {
                                TextButton(onClick = onRetry, enabled = !legacyAria2Unavailable) { Text("Retry") }
                            }
                            if (onUpdateUrl != null && !item.engine.equals("aria2", ignoreCase = true)) {
                                TextButton(onClick = {
                                    urlDraft = item.url
                                    showUpdateUrlDialog = true
                                }) { Text("Update URL") }
                            }
                            TextButton(onClick = onRemove) { Text("Remove") }
                        }
                    }

                    is DownloadState.Cancelled -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        FlowRow(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.End,
                            verticalArrangement = Arrangement.Center,
                        ) {
                            if (onUpdateUrl != null && !item.engine.equals("aria2", ignoreCase = true)) {
                                TextButton(onClick = {
                                    urlDraft = item.url
                                    showUpdateUrlDialog = true
                                }) { Text("Update URL") }
                            }
                            TextButton(onClick = onRemove) { Text("Remove") }
                        }
                    }

                    is DownloadState.Stopped -> {
                        Spacer(modifier = Modifier.height(8.dp))
                        TextButton(onClick = onRemove) { Text("Remove") }
                    }
                }
                if (showNativeRestartDialog) {
                    AlertDialog(
                        onDismissRequest = {
                            if (aria2NativeRestart?.loading != true) showNativeRestartDialog = false
                        },
                        title = { Text("Restart as a separate native download") },
                        text = {
                            Column {
                                Text(
                                    "The saved URL is only a suggestion. Confirm or enter its current full HTTP(S) URL. " +
                                        "Choose a new file path inside FetchX's app-specific downloads folder.",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                                OutlinedTextField(
                                    value = currentSourceUrl,
                                    onValueChange = { currentSourceUrl = it },
                                    label = { Text("Current HTTP(S) URL") },
                                    singleLine = true,
                                    enabled = aria2NativeRestart?.loading != true &&
                                        aria2NativeRestart?.newDownloadId == null,
                                )
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Switch(
                                        checked = confirmedDirectFile,
                                        onCheckedChange = { confirmedDirectFile = it },
                                        enabled = aria2NativeRestart?.loading != true &&
                                            aria2NativeRestart?.newDownloadId == null,
                                    )
                                    Text(
                                        "I confirm this is a direct file download, not a torrent, Metalink, or media/streaming job.",
                                        style = MaterialTheme.typography.bodySmall,
                                    )
                                }
                                OutlinedTextField(
                                    value = newDestination,
                                    onValueChange = { newDestination = it },
                                    label = { Text("New destination path") },
                                    singleLine = true,
                                    enabled = aria2NativeRestart?.loading != true &&
                                        aria2NativeRestart?.newDownloadId == null,
                                )
                                aria2NativeRestart?.error?.let { error ->
                                    Text(error, color = MaterialTheme.colorScheme.error)
                                }
                                aria2NativeRestart?.newDownloadId?.let { newId ->
                                    Text(
                                        "Created separate native download $newId. The aria2 job and files are unchanged.",
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                }
                            }
                        },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    onRestartAria2WithNative(
                                        currentSourceUrl,
                                        newDestination,
                                        confirmedDirectFile,
                                    )
                                },
                                enabled = aria2NativeRestart?.loading != true &&
                                    aria2NativeRestart?.newDownloadId == null &&
                                    currentSourceUrl.isNotBlank() && newDestination.isNotBlank() &&
                                    confirmedDirectFile,
                            ) {
                                Text(
                                    if (aria2NativeRestart?.loading == true) "Creating..." else "Create native download"
                                )
                            }
                        },
                        dismissButton = {
                            TextButton(
                                onClick = { showNativeRestartDialog = false },
                                enabled = aria2NativeRestart?.loading != true,
                            ) {
                                Text(if (aria2NativeRestart?.newDownloadId != null) "Done" else "Cancel")
                            }
                        },
                    )
                }
                if (showNativeTorrentRestartDialog) {
                    AlertDialog(
                        onDismissRequest = {
                            if (aria2NativeRestart?.loading != true) {
                                showNativeTorrentRestartDialog = false
                            }
                        },
                        title = { Text("Restart torrent as a separate native download") },
                        text = {
                            Column {
                                Text(
                                    "Provide a current v1 magnet URI or choose a .torrent file. FetchX verifies its info hash against the saved aria2 torrent.",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                                Row {
                                    TextButton(
                                        onClick = {
                                            restartFromTorrentFile = false
                                            currentTorrentMetadata = null
                                        },
                                        enabled = aria2NativeRestart?.loading != true,
                                    ) { Text("Use magnet") }
                                    TextButton(
                                        onClick = {
                                            restartFromTorrentFile = true
                                            currentTorrentMetadata = null
                                            selectedRestartTorrentFiles = emptySet()
                                            confirmedRestartTorrentSelection = false
                                            onChooseAria2TorrentFile { path, metadata ->
                                                currentTorrentPath = path
                                                currentTorrentMetadata = metadata
                                                selectedRestartTorrentFiles = emptySet()
                                                confirmedRestartTorrentSelection = false
                                            }
                                        },
                                        enabled = aria2NativeRestart?.loading != true &&
                                            aria2NativeRestart?.newDownloadId == null,
                                    ) { Text("Choose .torrent file") }
                                }
                                if (restartFromTorrentFile) {
                                    Text(
                                        currentTorrentPath.ifBlank { "No .torrent file selected" },
                                        style = MaterialTheme.typography.bodySmall,
                                    )
                                    currentTorrentMetadata?.let { metadata ->
                                        Text(
                                            "${metadata.name} · ${metadata.infoHash}",
                                            style = MaterialTheme.typography.bodySmall,
                                        )
                                        LazyColumn(
                                            modifier = Modifier.heightIn(max = 240.dp),
                                        ) {
                                            items(metadata.files, key = { it.index }) { file ->
                                                Row(verticalAlignment = Alignment.CenterVertically) {
                                                    Switch(
                                                        checked = file.index in selectedRestartTorrentFiles,
                                                        onCheckedChange = { selected ->
                                                            selectedRestartTorrentFiles =
                                                                if (selected) {
                                                                    selectedRestartTorrentFiles + file.index
                                                                } else {
                                                                    selectedRestartTorrentFiles - file.index
                                                                }
                                                            confirmedRestartTorrentSelection = false
                                                        },
                                                        enabled = aria2NativeRestart?.loading != true &&
                                                            aria2NativeRestart?.newDownloadId == null,
                                                    )
                                                    Text(
                                                        "${file.path} (${file.sizeBytes} bytes)",
                                                        style = MaterialTheme.typography.bodySmall,
                                                    )
                                                }
                                            }
                                        }
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            Switch(
                                                checked = confirmedRestartTorrentSelection,
                                                onCheckedChange = { confirmedRestartTorrentSelection = it },
                                                enabled = selectedRestartTorrentFiles.isNotEmpty() &&
                                                    aria2NativeRestart?.loading != true,
                                            )
                                            Text(
                                                "I reviewed the file list and selected the content to restart.",
                                                style = MaterialTheme.typography.bodySmall,
                                            )
                                        }
                                    }
                                } else {
                                    OutlinedTextField(
                                        value = currentMagnetUri,
                                        onValueChange = { currentMagnetUri = it },
                                        label = { Text("Current v1 magnet URI") },
                                        singleLine = true,
                                        enabled = aria2NativeRestart?.loading != true &&
                                            aria2NativeRestart?.newDownloadId == null,
                                    )
                                }
                                OutlinedTextField(
                                    value = newTorrentDestination,
                                    onValueChange = { newTorrentDestination = it },
                                    label = { Text("New destination directory") },
                                    singleLine = true,
                                    enabled = aria2NativeRestart?.loading != true &&
                                        aria2NativeRestart?.newDownloadId == null,
                                )
                                Text(
                                    "Choose a new directory inside FetchX's app-specific downloads folder. Existing output and partial data are never reused.",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Switch(
                                        checked = confirmedCurrentMagnet,
                                        onCheckedChange = { confirmedCurrentMagnet = it },
                                        enabled = aria2NativeRestart?.loading != true &&
                                            aria2NativeRestart?.newDownloadId == null,
                                    )
                                    Text(
                                        "I confirm this is the current source for the saved torrent and will select files on the new job.",
                                        style = MaterialTheme.typography.bodySmall,
                                    )
                                }
                                aria2NativeRestart?.error?.let { error ->
                                    Text(error, color = MaterialTheme.colorScheme.error)
                                }
                                aria2NativeRestart?.newDownloadId?.let { newId ->
                                    Text(
                                        "Created separate native torrent $newId. Open it to review the file list and confirm a fresh selection. The aria2 job is unchanged.",
                                        color = MaterialTheme.colorScheme.primary,
                                    )
                                }
                            }
                        },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    if (restartFromTorrentFile) {
                                        onRestartAria2TorrentFileWithNative(
                                            currentTorrentPath,
                                            newTorrentDestination,
                                            selectedRestartTorrentFiles.sorted(),
                                            confirmedCurrentMagnet,
                                            confirmedRestartTorrentSelection,
                                        )
                                    } else {
                                        onRestartAria2TorrentWithNative(
                                            currentMagnetUri,
                                            newTorrentDestination,
                                            confirmedCurrentMagnet,
                                        )
                                    }
                                },
                                enabled = aria2NativeRestart?.loading != true &&
                                    aria2NativeRestart?.newDownloadId == null &&
                                    (if (restartFromTorrentFile) {
                                        currentTorrentPath.isNotBlank() &&
                                            currentTorrentMetadata != null &&
                                            selectedRestartTorrentFiles.isNotEmpty() &&
                                            confirmedRestartTorrentSelection
                                    } else {
                                        currentMagnetUri.startsWith("magnet:")
                                    }) &&
                                    newTorrentDestination.isNotBlank() &&
                                    confirmedCurrentMagnet,
                            ) {
                                Text(
                                    if (aria2NativeRestart?.loading == true) "Creating..." else "Create native torrent"
                                )
                            }
                        },
                        dismissButton = {
                            TextButton(
                                onClick = { showNativeTorrentRestartDialog = false },
                                enabled = aria2NativeRestart?.loading != true,
                            ) {
                                Text(if (aria2NativeRestart?.newDownloadId != null) "Done" else "Cancel")
                            }
                        },
                    )
                }
                if (showUpdateUrlDialog && onUpdateUrl != null) {
                    AlertDialog(
                        onDismissRequest = { showUpdateUrlDialog = false },
                        title = { Text("Update download URL") },
                        text = {
                            OutlinedTextField(
                                value = urlDraft,
                                onValueChange = { urlDraft = it },
                                label = { Text("New URL") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        },
                        confirmButton = {
                            TextButton(
                                onClick = {
                                    onUpdateUrl(item.id, urlDraft)
                                    showUpdateUrlDialog = false
                                },
                                enabled = urlDraft.isNotBlank(),
                            ) {
                                Text("Update")
                            }
                        },
                        dismissButton = {
                            TextButton(onClick = { showUpdateUrlDialog = false }) {
                                Text("Cancel")
                            }
                        },
                    )
                }
            }
        }
    }
}

private fun canOfferNativeRestart(item: DownloadItem): Boolean {
    if (!item.engine.equals("aria2", ignoreCase = true)) return false
    val scheme = runCatching { java.net.URI(item.url).scheme?.lowercase() }.getOrNull()
    if (scheme != "http" && scheme != "https") return false
    if (isMediaHttpSource(item.url)) return false
    if (item.state is DownloadState.Completed ||
        item.state is DownloadState.PublicationPending ||
        item.state is DownloadState.Seeding ||
        item.state is DownloadState.Stopped
    ) return false
    return item.fileName.substringAfterLast('.', "").lowercase() !in setOf(
        "aac", "avi", "flac", "m3u8", "m4a", "m4v", "mkv", "mov", "mp3", "mp4",
        "mpd", "mpeg", "mpg", "ogg", "ts", "wav", "webm", "wma", "wmv",
    )
}

private fun canOfferNativeTorrentRestart(item: DownloadItem): Boolean {
    if (!item.engine.equals("aria2", ignoreCase = true)) return false
    if (!item.url.startsWith("magnet:", ignoreCase = true) &&
        !item.url.startsWith("torrent+file:", ignoreCase = true)
    ) return false
    return item.state !is DownloadState.Completed &&
        item.state !is DownloadState.PublicationPending &&
        item.state !is DownloadState.Seeding &&
        item.state !is DownloadState.Stopped
}

private fun isMediaHttpSource(url: String): Boolean {
    val extension = runCatching {
        java.net.URI(url).path?.substringAfterLast('/')?.substringAfterLast('.')?.lowercase()
    }.getOrNull()
    return extension in setOf(
        "aac", "avi", "flac", "m3u8", "m4a", "m4v", "mkv", "mov", "mp3", "mp4",
        "mpd", "mpeg", "mpg", "ogg", "ts", "wav", "webm", "wma", "wmv",
    )
}

private fun safeAria2SourceSuggestion(url: String): String =
    runCatching {
        val parsed = java.net.URI(url)
        if ((parsed.scheme.equals("http", ignoreCase = true) ||
                parsed.scheme.equals("https", ignoreCase = true)) &&
            parsed.userInfo == null && parsed.fragment == null && !isMediaHttpSource(url)
        ) {
            url
        } else {
            ""
        }
    }.getOrDefault("")

@Composable
private fun DownloadStateBadge(state: DownloadState) {
    val scheme = MaterialTheme.colorScheme
    val label = when (state) {
        is DownloadState.Active -> "Downloading"
        is DownloadState.Queued -> "Queued"
        is DownloadState.MetadataAcquiring -> "Preparing"
        is DownloadState.Recovering -> "Recovering"
        is DownloadState.Seeding -> "Seeding"
        is DownloadState.Paused -> "Paused"
        is DownloadState.PublicationPending -> "Publishing"
        is DownloadState.Completed -> "Complete"
        is DownloadState.Failed -> "Failed"
        is DownloadState.Cancelled -> "Cancelled"
        is DownloadState.Stopped -> "Stopped"
    }
    val (containerColor, contentColor) = when (state) {
        is DownloadState.Active -> scheme.primaryContainer to scheme.onPrimaryContainer
        is DownloadState.Seeding,
        is DownloadState.PublicationPending -> scheme.tertiaryContainer to scheme.onTertiaryContainer
        is DownloadState.Failed -> scheme.errorContainer to scheme.onErrorContainer
        else -> scheme.surfaceContainerHigh to scheme.onSurfaceVariant
    }

    Surface(
        shape = MaterialTheme.shapes.extraSmall,
        color = containerColor,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            color = contentColor,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
        )
    }
}

private fun downloadStateIcon(state: DownloadState) = when (state) {
    is DownloadState.Active -> Icons.Default.Download
    is DownloadState.Queued -> Icons.Default.Schedule
    is DownloadState.MetadataAcquiring,
    is DownloadState.Recovering -> Icons.Default.Sync
    is DownloadState.Seeding -> Icons.Default.CloudUpload
    is DownloadState.Paused -> Icons.Default.PauseCircle
    is DownloadState.PublicationPending -> Icons.Default.Publish
    is DownloadState.Completed -> Icons.Default.CheckCircle
    is DownloadState.Failed -> Icons.Default.Error
    is DownloadState.Cancelled -> Icons.Default.Cancel
    is DownloadState.Stopped -> Icons.Default.Stop
}

@Composable
private fun TorrentTelemetryDetails(telemetry: TorrentTelemetry) {
    val peers = when {
        telemetry.connectedPeers != null && telemetry.totalPeers != null ->
            "${telemetry.connectedPeers}/${telemetry.totalPeers}"
        telemetry.peerCount != null -> telemetry.peerCount.toString()
        else -> "Unavailable"
    }
    val completedPeers = telemetry.completedPeerCount?.toString() ?: "Unavailable"
    val seeds = telemetry.seedCount?.toString() ?: "Unavailable"
    val download = telemetry.downloadSpeedBytesPerSecond?.let(::formatSpeed) ?: "Unavailable"
    val upload = telemetry.uploadSpeedBytesPerSecond?.let(::formatSpeed) ?: "Unavailable"
    Text(
        text = "Peers: $peers · Complete: $completedPeers · Seeds: $seeds",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(
        text = "Down: $download · Up: $upload",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(
        text = "Uploaded: ${telemetry.uploadedBytes?.let(::formatBytes) ?: "Unavailable"} · Ratio: ${telemetry.shareRatio?.let { "%.3f".format(it) } ?: "Unavailable"}",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(
        text = "Trackers: ${telemetry.trackerUris?.joinToString().takeUnless { it.isNullOrBlank() } ?: "Unavailable"}",
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
}

// -- Priority badge --

@Composable
private fun PriorityBadge(priority: DownloadPriority) {
    val (label, containerColor) = when (priority) {
        DownloadPriority.LOW ->
            "Low" to MaterialTheme.colorScheme.surfaceContainerHigh
        DownloadPriority.NORMAL ->
            "Normal" to MaterialTheme.colorScheme.surfaceVariant
        DownloadPriority.HIGH ->
            "High" to MaterialTheme.colorScheme.primaryContainer
        DownloadPriority.CRITICAL ->
            // CRITICAL is treated as HIGH at the UI layer — never shown as a separate value.
            "High" to MaterialTheme.colorScheme.primaryContainer
    }
    Surface(
        shape = MaterialTheme.shapes.extraSmall,
        color = containerColor,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 4.dp),
        )
    }
}

// -- Formatting helpers --

internal fun formatSpeed(bytesPerSec: Long): String = when {
    bytesPerSec >= 1_048_576 -> String.format("%.1f MB/s", bytesPerSec / 1_048_576.0)
    bytesPerSec >= 1_024 -> String.format("%.0f KB/s", bytesPerSec / 1_024.0)
    else -> "$bytesPerSec B/s"
}

internal fun remainingDownloadBytes(totalBytes: Long?, downloadedBytes: Long): Long? {
    val total = totalBytes?.takeIf { it > 0L } ?: return null
    if (downloadedBytes < 0L) return null
    return (total - downloadedBytes).coerceAtLeast(0L)
}

internal fun formatEta(seconds: Long): String = when {
    seconds < 60 -> "${seconds}s"
    seconds < 3_600 -> "${seconds / 60}m ${seconds % 60}s"
    else -> "${seconds / 3_600}h ${(seconds % 3_600) / 60}m"
}

internal fun formatBytes(bytes: Long): String = when {
    bytes >= 1_073_741_824 -> String.format("%.2f GB", bytes / 1_073_741_824.0)
    bytes >= 1_048_576 -> String.format("%.1f MB", bytes / 1_048_576.0)
    bytes >= 1_024 -> String.format("%.0f KB", bytes / 1_024.0)
    else -> "$bytes B"
}

/**
 * Maps a raw failure reason string to a user-readable message.
 *
 * Raw reasons from Rust or the bridge may contain internal state-machine names,
 * JNA exception fragments, or other technical detail that should never be shown directly.
 * This function strips such content and returns a clean, user-facing description.
 */
internal fun sanitizeFailureReason(reason: String): String {
    if (reason.isBlank()) return "Unknown error"

    // Patterns that indicate an internal/technical message — replace entirely.
    val internalPatterns = listOf(
        "java.", "android.", "kotlin.", "uniffi.", "jni", "jna",
        "exception", "nullpointer", "illegalstate", "illegalargument",
        "stacktrace", "at dev.", "caused by", "panicked at",
    )
    val lower = reason.lowercase()
    if (internalPatterns.any { lower.contains(it) }) {
        return "Download failed. Please try again."
    }

    // Translate known error strings (matching messages from error.rs) to friendly text.
    when {
        lower.contains("the http request failed") ->
            return "The connection to the download server failed or was interrupted. Try again."
        lower.contains("the server rejected the request") || Regex("error [45]\\d\\d").containsMatchIn(lower) -> {
            val code = Regex("(\\d{3})").find(reason)?.value ?: ""
            return if (lower.contains("4")) {
                "The server rejected the request${if (code.isNotEmpty()) " (error $code)" else ""}. The URL may be invalid or require login."
            } else {
                "The server returned an error${if (code.isNotEmpty()) " ($code)" else ""}. Try again in a few minutes."
            }
        }
        lower.contains("the server returned an error") ->
            return reason // already friendly — pass through
        lower.contains("built-in media processor failed") || lower.contains("merging the video and audio") ->
            return "The video and audio tracks could not be merged. Try retrying — if it keeps failing, the format may not be supported."
        lower.contains("media processor could not be initialized") || lower.contains("media processing is unavailable") ->
            return "Media processing is unavailable. Restart FetchX and try again."
        lower.contains("separate output files") || lower.contains("video and audio could not be combined") ->
            return "The download finished but the video and audio could not be combined. Try a different quality or format."
        lower.contains("sftp") ->
            return "Could not connect via SFTP. Check the address, username, and that the server is reachable."
        lower.contains("sha-256") || lower.contains("checksum did not match") || lower.contains("sha256 mismatch") ->
            return "The downloaded file appears to be corrupted — the checksum did not match. Try downloading again."
    }

    // Translate known Rust-level error tokens to friendly text.
    return when {
        lower.contains("network") || lower.contains("connect") || lower.contains("timeout") ->
            "Network error. Check your connection and retry."
        lower.contains("storage") || lower.contains("disk") || lower.contains("space") ||
                lower.contains("io error") || lower.contains("file") ->
            "Storage error. Check available space and retry."
        lower.contains("not found") || lower.contains("404") ->
            "File not found on the server."
        lower.contains("forbidden") || lower.contains("403") || lower.contains("unauthori") ->
            "Access denied by the server."
        lower.contains("invalid url") || lower.contains("url") ->
            "Invalid download URL."
        lower.contains("cancelled") || lower.contains("canceled") ->
            "Download was cancelled."
        // Reason is short enough to show, but only if it carries no structural signs
        // of an internal origin: colons (e.g. "state_machine: invalid_transition"),
        // snake_case tokens (words joined by underscores, e.g. "invalid_state"),
        // or identifiers typical of Rust/bridge internals.
        // A string that contains neither colons nor underscore-joined lower-case tokens
        // is considered safe to surface verbatim.
        reason.length <= 80 &&
                !reason.contains(':') &&
                !Regex("[a-z]+_[a-z]").containsMatchIn(reason) -> reason
        else -> "Download failed. Please try again."
    }
}
