# Security Policy

## Safety & Anti-Cheat Design

**EvoShift TCU** is engineered from the ground up to be transparent, read-only, and safe for both offline and online Assetto Corsa EVO sessions:

- **Strictly Read-Only Telemetry:** Opens Assetto Corsa EVO shared memory maps (`Local\acevo_pmf_*`) exclusively with `OpenFileMappingW(FILE_MAP_READ, 0, ...)`. It never calls `CreateFileMappingW`, never writes to game memory, never injects DLLs, and never modifies game files.
- **Focus-Guarded Input:** Dispatches standard Windows `SendInput` keyboard events only when `AssettoCorsaEVO.exe` is the foreground window. Key holds are automatically released on drop/exit.
- **No Network Activity:** EvoShift TCU performs zero telemetry uploads, zero update checks, and zero external network connections.
- **Standard Windows OS DLLs Only:** Release binaries are statically linked against the C runtime (`+crt-static`) and audited in CI (`dumpbin /dependents` on MSVC, `objdump -p` on GNU) to ensure zero third-party runtime DLLs are required or bundled.

## Windows Defender SmartScreen Notice

Because **EvoShift TCU** is a free, independent, unsigned open-source executable (without an expensive EV code-signing certificate), Windows Defender SmartScreen may display *"Windows protected your PC"* on first launch.

You can verify the integrity of your download in three ways:

1. **Verify SHA-256 Hash (Recommended):** Download `SHA256SUMS.txt` from the same GitHub Release and run in PowerShell:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\evoshift-tcu-v1.0.0-win64.zip
   Get-FileHash -Algorithm SHA256 .\evoshift-tcu.exe
   ```
   Confirm the printed hex string matches `SHA256SUMS.txt` exactly.
2. **Inspect Public CI Build Logs:** Every official release is built cleanly from tagged source code by GitHub Actions (`.github/workflows/release.yml`).
3. **Compile from Source:** Install Rust stable on Windows and run `cargo build --release --bin evoshift-tcu`.

## Reporting a Vulnerability

If you discover a security issue, unsafe memory handling, unintended key-injection behavior, or privilege-escalation risk:

- Please open a **Private Security Advisory** on GitHub (`https://github.com/apoS1ken/evoshift-tcu/security/advisories/new`) if possible, or file an issue at `https://github.com/apoS1ken/evoshift-tcu/issues` with the `[SECURITY]` prefix (do not include personal tokens or sensitive system data).
- Include the EvoShift TCU version, Windows version, and clear reproduction steps.

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `1.0.x` | Yes |
| `< 1.0.0` (pre-release dev builds) | No |
