# Contributing to EvoShift TCU

Thank you for contributing to **EvoShift TCU**. This guide covers the Windows build toolchain, quality gates, closed-loop evaluation, zero-DLL auditing, and offline replay testing.

- Back to [README](../README.md) · [Architecture Reference](ARCHITECTURE.md) · [Security Policy](../SECURITY.md)

---

## 1. Development Environment (Windows)

EvoShift TCU targets **Windows 10/11 (x64)** using either:
- **`stable-x86_64-pc-windows-gnu`** (WinLibs MinGW-w64 POSIX/MSVCRT)
- **`stable-x86_64-pc-windows-msvc`** (Visual Studio C++ Build Tools)

If using WinLibs MinGW in PowerShell, ensure `mingw64\bin` and `.cargo\bin` are on `PATH`.

---

## 2. Build Profiles (`Cargo.toml`)

| Profile | Command | Purpose |
| :--- | :--- | :--- |
| **`dev` (Tests)** | `cargo test -- --nocapture` | Runs all 67 unit & scenario tests in `tests/tcu_scenarios.rs` |
| **`fast-test`** | `cargo run --profile fast-test --bin evoshift_eval` | Fast optimized closed-loop virtual-gearbox evaluator (`opt-level = 1`, zero bloat in main `.exe`) |
| **`release`** | `cargo build --release --bin evoshift-tcu` | Production single `.exe` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`) |

---

## 3. Quality Gates (Required Before PRs)

Run all four checks locally and verify zero failures/warnings:

```powershell
cargo clippy --all-targets -- -D warnings
cargo test -- --nocapture
cargo run --profile fast-test --bin evoshift_eval -- --synthetic-only
cargo build --release --bin evoshift-tcu
```

### Zero Third-Party DLL Audit
Verify that the release executable imports **only** standard Windows OS DLLs (no `vcruntime`, `msvcp`, `libgcc`, `libstdc++`, or `libwinpthread`):

```powershell
# GNU (MinGW)
objdump -p target\release\evoshift-tcu.exe | Select-String "DLL Name:"

# MSVC (CI uses this with RUSTFLAGS="-C target-feature=+crt-static")
dumpbin /dependents target\release\evoshift-tcu.exe
```

---

## 4. Closed-Loop Evaluator (`evoshift_eval`) & Offline Replay

Benchmark TCU logic across real recordings and 6 synthetic stress archetypes without launching AC EVO:

```powershell
# Full 3-layer scorecard (real recordings + 6 synthetic archetypes + Adaptive ON/OFF A/B)
cargo run --profile fast-test --bin evoshift_eval -- --recordings dist/recordings --verbose

# CI-safe synthetic stress course (24 scenarios + 12 A/B + 6 mode separation checks)
cargo run --profile fast-test --bin evoshift_eval -- --synthetic-only

# Save and compare baselines across tuning changes
cargo run --profile fast-test --bin evoshift_eval -- --recordings dist/recordings --save-baseline baseline.json
cargo run --profile fast-test --bin evoshift_eval -- --recordings dist/recordings --compare-baseline baseline.json
```

You can also inspect individual sessions with the lightweight example runner:

```powershell
cargo run --release --example replay_jsonl -- <path\to\session.jsonl> sport
```

---

## 5. Engineering & Safety Rules

1. **Read-Only Shared Memory Only:** Never call `CreateFileMappingW` on AC EVO map names. Always use `OpenFileMappingW(FILE_MAP_READ, 0, ...)`.
2. **Non-Blocking 200 Hz Worker Loop:** Keep disk I/O, audio playback, and UI rendering off the critical TCU tick path.
3. **Preserve ABI Safety:** Keep `#[repr(C, packed(4))]`, `u8` booleans, `read_unaligned`, and all 8 compile-time size assertions in `src/telemetry/raw_structs.rs`.
4. **Preserve User Profiles & Config:** Never commit personal `config.json`, `profiles/`, `recordings/`, `*.jsonl`, or compiled `.exe` binaries.
5. **Focus-Safe Input:** Keep `SendInput` guarded by `is_acevo_focused()` and ensure `Drop` releases any held key.
