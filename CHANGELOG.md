# Changelog

## 0.6.3 — 2026-12-08

### Changed

- Moved **Reopen tabs at startup** to **Settings → Appearance → Startup**.
- Improved terminal responsiveness during heavy output, limited searches to 10,000 matches, and reduced disk writes while adjusting workspace zoom.
- Updated the graphics, terminal, RDP, and database dependencies. Building Relay from source now requires Rust 1.95 or newer.

### Fixed

- Set the Windows taskbar icon directly on the main window and detached sessions so it no longer depends on which window has focus.
- Restored system clipboard integration and preserved the terminal's accessible role after the graphics framework update.
- Centered the reconnect and edit actions shown after connection failures.

### Security

- Remote terminal programs can write to the local clipboard via OSC 52 only when enabled in **Settings → Terminal**.
- Relay asks for confirmation before shared-library changes can redirect a saved connection to a different host.
- SSH password prompts accept requests from the OpenSSH process Relay started and wait for an interactive answer.
- MySQL connection strings cannot disable certificate or hostname verification through URL flags. Windows SQL authentication now uses a patched random-number dependency.

[Full changelog](https://github.com/nurlennart/relay/compare/v0.6.2...v0.6.3)

## 0.6.2 — 2026-11-17

### Changed

- Refined Settings with clearer sections, consistent controls, keyboard-friendly theme choices, and layouts that adapt to smaller windows and enlarged text.
- Improved the connection library with resizable columns, saved column widths, and more compact layouts.
- Kept remote addresses visible in existing session headers and tab-bar space, preserving room for terminals, desktops, and file browsers.
- CSV, JSON, SSH config, and RDP imports now load in the background with a cancellable loading state. Import previews render only visible rows to keep large libraries responsive.

### Fixed

- Improved keyboard navigation, focus indicators, accessible names, selection states, and form labels throughout navigation, connection rows, tabs, palettes, and file-browser controls.
- Exposed terminal output, cursor positions, and selections to assistive technology, with output announcements limited to the focused terminal's live view.
- Kept connection-dialog actions and validation messages visible in smaller windows, and made connection failures easier to recover from with reconnect and edit actions.
- Kept transfer actions visible in compact split panes, and improved placeholder contrast in light themes.
- Kept import errors inside the review dialog and ensured cancelled imports cannot change the library when their background work finishes.

[Full changelog](https://github.com/nurlennart/relay/compare/v0.6.1...v0.6.2)

## 0.6.1 — 2026-11-16

### Changed

- The commit ID in Settings now opens its GitHub commit page. Clicking the version still copies the full build information.

### Fixed

- RDP on macOS and Linux now refreshes cursor hiding when you click the remote desktop or return to its window, addressing the local pointer remaining visible over the remote pointer.
- Deleted connections are removed from the library's recent history after startup, saves, refreshes, and background syncs. Other libraries' history is preserved, and failed loads do not clear recents.

[Full changelog](https://github.com/nurlennart/relay/compare/v0.6.0...v0.6.1)
