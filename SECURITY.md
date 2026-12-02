# Security, Code Signing & Privacy Policy — VONRYX

## Code Signing Policy
- Official releases of **VONRYX** are built exclusively from this public GitHub repository (`https://github.com/Holopocran/Vonryx`) via GitHub-hosted Actions runners (`.github/workflows/release.yml`).
- Update packages are cryptographically verified using Ed25519 signatures via `tauri-plugin-updater`.
- Free code signing (when enabled) is provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).
- **Team roles:**
  - **Committers & Reviewers:** Repository maintainers (`@Holopocran`).
  - **Approvers:** Repository owner (`@Holopocran`).
- Only release artifacts built directly from tagged commits on `main` (`v*.*.*`) are submitted for release signing.

## Privacy Policy
- **VONRYX does not collect, sell, or transmit personal telemetry or analytics.**
- All diagnostics, benchmark sessions, game backups, and preferences are stored **100% locally** on the user's PC under `%LOCALAPPDATA%\VONRYX\`.
- The only outbound network requests made by VONRYX are:
  1. Public Steam / GOG store metadata APIs to download game cover artwork and studio/release metadata (cached locally).
  2. GitHub Releases (`https://github.com/Holopocran/Vonryx/releases/latest/download/latest.json`) to check for and download signed application updates.

## Reporting a Vulnerability
If you discover a security issue in VONRYX, please open a private security advisory on GitHub (`https://github.com/Holopocran/Vonryx/security/advisories`) or contact the repository owner directly before public disclosure.
