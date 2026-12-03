# BitTorrent and magnet support

FetchX handles new magnet links and local `.torrent` files with the shared Rust
`NativeTorrentEngine`, backed by `librqbit`. Legacy aria2 download and torrent
records remain readable for compatibility but are not dispatched to an aria2
runtime. Eligible legacy records can be restarted as separate native jobs only
after explicit user confirmation.

## Shared torrent handling

- `DownloadSource` validates magnet URIs, requires one valid `urn:btih` hash,
  bounds URI and tracker counts, and accepts only HTTP, HTTPS, and UDP trackers.
- Shared metainfo parsing accepts canonical BitTorrent v1 files, computes the
  info hash from the original encoded `info` dictionary, and exposes the name,
  size, file list, piece information, and trackers.
- Metainfo validation rejects malformed bencode, oversized inputs/file lists,
  inconsistent piece metadata, unsafe path segments, duplicate/conflicting
  paths, and Windows device names before an engine receives the metainfo.
- Confirmed torrent file selections and selected byte totals are persisted in
  torrent metadata and applied by the native engine.

## Native engine lifecycle

- Native torrent transfers are handled by one `librqbit::Session` per engine
  instance and remain behind `EngineKind::NativeTorrent`.
- Magnet downloads persist `Preparing`, `MetadataAcquiring`, and `Downloading`
  transitions. Cancellation and pause signals interrupt metadata acquisition.
- Successful native transfers persist `Downloading` → `Completed` → `Seeding`.
  Progress checkpoints are conditional on both the status and the prior
  timestamp, preventing a stale checkpoint from overwriting a lifecycle
  transition or newer progress.
- Pausing removes the torrent from the active session with payload deletion
  disabled, allowing the queue worker and its resources to be released. Resume
  requeues the item and adds it to the session again.
- Cancellation and failure also remove the session entry without deleting
  downloaded data. Cleanup failures are returned rather than treated as
  successful cancellation.
- Stop Seeding removes the in-session torrent with payload deletion disabled.
  CoreServices persists the terminal `Stopped` state. No ratio- or time-based
  seeding policy is currently implemented.
- Restart recovery is FetchX-managed; librqbit session persistence is disabled.
  Interrupted active states are requeued, and completed files are revalidated
  by librqbit when the torrent is added again.

## Legacy aria2 records

- The aria2 runtime and RPC dispatch path have been removed. The persisted
  `aria2` engine kind and torrent metadata fields are retained for compatibility.
- CoreServices can assess eligible legacy records and, after explicit user
  confirmation, create a separate native job. This does not restart aria2 or
  mutate the original job into a native transfer.

## Validation status and limitations

- Automated native-engine tests exercise pause → resume → cancel using a
  local private synthetic torrent without a seeder, and verify that session
  entries are removed.
- A separate native-engine test verifies completion of an already-present,
  hash-valid synthetic payload, persisted 100% progress, transition to
  seeding, and Stop Seeding while preserving the payload. This does not prove
  that a torrent payload was transferred from a peer.
- End-to-end transfer from a controlled torrent seeder and Android-device
  lifecycle validation must be reported separately and only after they are
  actually observed.
