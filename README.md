# koma

A macOS menu-bar timer for focused sessions. When you decide to spend 25 minutes
on one thing, you press start and the menu bar counts down. Every session is
written to a plain file, and a dashboard shows what you focused on today and
through the week.

koma is local-first. There is no account, no server, and no network call. You
sync the data folder yourself, with Syncthing or anything else that copies files.

## What it looks like

- **The menu bar** shows `24:59` while a session runs, and nothing when idle.
- **The popover** takes a title, a project, and a duration, and starts. Presets
  are one click. Stop records what ran; Cancel records nothing.
- **The dashboard** has a Today tab (project bars and the session list) and a
  Week tab (projects by day, Monday to Sunday).

## The data folder

The default is `~/Library/Application Support/koma/`. Choose another from the
tray menu with **Choose data folder…** — point it at a Syncthing folder to share
sessions between Macs.

```
koma/
  sessions/
    sessions-<device-id>.jsonl     one file per Mac, one line per session
  presets.json                     the shared preset list
  device.json                      this Mac's id (not synced)
  running.json                     the session in progress (not synced)
  cache.db                         the SQLite cache (not synced, disposable)
```

Only `sessions/` and `presets.json` need to reach the other Mac. Each Mac writes
only its own `sessions-<device-id>.jsonl`, so two Macs never edit the same file
and Syncthing has nothing to conflict on. `presets.json` is the one file that can
conflict; koma reads any `presets.sync-conflict-*.json` beside it and keeps the
newest copy of each preset.

### One session, as stored

```json
{"v":1,"id":"0199a2c4-5d31-7c8e-9a11-2f9b7c0d4e10","device":"7f3a2b1c","title":"triage sakuin issue","project":"sakuin","started_at":"2026-12-13T09:41:07+07:00","seconds":1500,"target_seconds":1500,"end":"completed"}
```

`end` is `completed` when the countdown reached zero, and `stopped` when you
ended it by hand. A cancelled session writes no line at all. A line is written
once and never edited, so fixing a wrong session is a matter of appending a new
line later, not rewriting the file.

## Building

Needs Rust 1.85 or newer, the `wasm32-unknown-unknown` target, and Trunk.

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked

trunk build          # writes dist/, which the Tauri build embeds
cargo test           # the rules: record, log, clock, presets, cache, labels
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/verify.sh   # format, wasm build, clippy, tests in one go
cargo tauri dev      # the app, on a Mac
cargo tauri build    # an ad-hoc signed .app
```

`trunk build` comes first: `cargo build` embeds `dist/`, and Tauri refuses to
compile when that folder is missing. On a Mac, `cargo tauri build` runs
`trunk build --release` for you.

Build the bundle on a Mac. The tray, the panel, and the notifications are AppKit
work, and nothing in Parts 5 to 7 of the plan can compile anywhere else.

## Where the code lives

| Path | What it holds |
| --- | --- |
| `crates/koma-core` | The session record, the append-only log, the clock, presets, the cache. Builds for the host and for wasm. |
| `crates/koma-ui` | The Leptos views. One bundle serves both windows, chosen by `?view=popover` or `?view=dashboard`. |
| `src-tauri` | The tray, the panel, notifications, the file watcher, and the IPC commands. |

`koma-core` holds one definition of `Session`, and both the backend and the views
read it, so the record format cannot drift between them.

## Updates

koma checks for updates at launch in a release build. It reads `latest.json`
from the newest GitHub release, verifies a minisign signature over the download
with the key in `plugins.updater.pubkey`, installs the new app in place, and
restarts. A session that is running at launch skips the check for that launch,
so the restart cannot cut it.

That signature comes from the key of the person who publishes the release. It
does not need an Apple certificate. Generate the key pair one time:

```sh
cargo tauri signer generate -w ~/.tauri/koma.key
```

Paste the public key that the command prints into `plugins.updater.pubkey` in
`src-tauri/tauri.conf.json`.

## Release

koma lives on GitHub at `qunm00/koma`, which is the primary remote. `tangled` is
a second remote.

A `v*` tag builds the Apple Silicon app and attaches these files to the GitHub
release:

- `koma_<version>_aarch64.dmg`, for a manual install.
- `koma.app.zip` and `koma.app.zip.sha256`, for a manual install without the dmg.
- `koma.app.tar.gz` and `koma.app.tar.gz.sig`, for the updater.
- `latest.json`, the manifest that the app reads to find an update.

The workflow runs `bash scripts/verify.sh`, refuses an empty signing key, a
placeholder public key, or a tag that disagrees with the version in
`src-tauri/tauri.conf.json`. The bundle is ad-hoc signed and not notarised.

Two secrets live on the `release` environment: `TAURI_SIGNING_PRIVATE_KEY` and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Push a tag to start the workflow:

```sh
git tag -a v0.1.0 -m "v0.1.0"
git push origin v0.1.0
```

## Licence

MIT. See `LICENSE`.
