# Security, Code Signing & Privacy Policy — VONRYX

## Code Signing Policy
- Official releases of **VONRYX** are built exclusively from this public GitHub repository (`https://github.com/Holopocran/Vonryx`) via GitHub-hosted Actions runners (`.github/workflows/release.yml`).
- Update packages are cryptographically verified using Ed25519 signatures via `tauri-plugin-updater`.
- Elevation on Windows uses native Win32 `ShellExecuteExW("runas")` with zero PowerShell spawns and zero `schtasks.exe` persistence calls (optional autostart uses the standard user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` registry key visible in Windows Task Manager).
- Free code signing (when enabled) is provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).
- **Team roles:**
  - **Committers & Reviewers:** Repository maintainers (`@Holopocran`).
  - **Approvers:** Repository owner (`@Holopocran`).
- Only release artifacts built directly from tagged commits on `main` (`v*.*.*`) are submitted for release signing.

## Privacy Policy
- **VONRYX does not collect, sell, or transmit personal telemetry or analytics.**
- All diagnostics, benchmark sessions, game backups, filter presets, and preferences are stored **100% locally** on the user's PC under `%LOCALAPPDATA%\VONRYX\`.
- Local PC library sync (`Steam`, `Epic Games`, `GOG Galaxy`, `Playnite`, `EA app`, `Ubisoft Connect`, `Xbox`, `Battle.net`, `Riot`, `Amazon`, `itch.io`, `Rockstar`, `Minecraft`) reads local files and databases strictly in **read-only mode** (native `winsqlite3.dll` `SQLITE_OPEN_READONLY` and pure-Rust LiteDB v4 reader).
- The only outbound network requests made by VONRYX are:
  1. Read-only public game metadata APIs configurable in **Settings → Metadata Sources** (Steam Store, Xbox / Microsoft Store, GOG Catalog, LaunchBox GamesDB, CheapShark, plus optional user-provided SteamGridDB, RAWG.io, or Steam Web API keys) to fetch cover artwork, studio, genres, and release year (cached locally).
  2. GitHub Releases (`https://github.com/Holopocran/Vonryx/releases/latest/download/latest.json`) to check for and download Ed25519-signed application updates in the background (never while a game capture is active).

## Reporting a Vulnerability
If you discover a security issue in VONRYX, please open a private security advisory on GitHub (`https://github.com/Holopocran/Vonryx/security/advisories`) or contact the repository owner directly before public disclosure.
