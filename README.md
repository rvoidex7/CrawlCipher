# CrawlCipher

[![CrawlCipher Release](https://img.shields.io/github/v/release/rvoidex7/CrawlCipher?color=blue&label=CrawlCipher)](https://github.com/rvoidex7/CrawlCipher/releases)
[![Core Version](https://img.shields.io/github/v/tag/rvoidex7/CrawlCipher?filter=core-v%2A&label=Core&color=orange)](https://github.com/rvoidex7/CrawlCipher/tags)
[![TUI Version](https://img.shields.io/github/v/tag/rvoidex7/CrawlCipher?filter=tui-v%2A&label=TUI&color=red)](https://github.com/rvoidex7/CrawlCipher/tags)
[![Contract Version](https://img.shields.io/github/v/tag/rvoidex7/CrawlCipher?filter=contract-v%2A&label=Contract&color=green)](https://github.com/rvoidex7/CrawlCipher/tags)

A full-stack, terminal-based dApp demonstrating **deterministic state hashing**, **cryptographic fairness**, and **Soroban smart contract integration** on the Stellar blockchain.

The primary focus of this project is resolving trust and manipulation issues in decentralized interactive systems through cryptographic proofs.

Detailed gameplay and architecture guides are available on the [Online Documentation Wiki](https://rvoidex7.github.io/r7notes/Github-Projects/CrawlCipher).

<table width="100%">
  <tr>
    <td valign="middle">
      <h2>🏅 Certified Project</h2>
      <b>KOD:2026 – Kodla,</b><br/>
      <b>Yapay Zeka Zincirlerini Kır</b><br/>
      <i>Rise In × Patika</i>
    </td>
    <td valign="middle">
      <a href="https://www.risein.com/programs/-kod2026-kodla-yapay-zeka-zincirlerini-kr">
        <img height="180" alt="KOD:2026 Program" src="https://github.com/user-attachments/assets/d6335b38-f49d-4547-8162-0b060d083b77" />
      </a>
    </td>
    <td valign="middle">
      <a href="https://www.risein.com/certificates/QOhabGtB">
        <img height="180" alt="KOD:2026 Certificate" src="https://github.com/user-attachments/assets/03b01c44-da1e-4115-91c6-3225f7ae6fc7" />
      </a>
    </td>
  </tr>
</table>


https://github.com/user-attachments/assets/2ccbec21-18a8-448a-ae41-9b4ea0812624


## Deployed Smart Contract (Stellar Testnet)

| Field | Value |
|---|---|
| **Contract ID** | `CBW63QCKMVUFUYA23CWBGEXOCCPMYIFBFCGBI4FRAV3NE4DPX264QYHR` |
| **Network** | Stellar Testnet |
| **Explorer** | [View on Stellar Expert](https://stellar.expert/explorer/testnet/contract/CBW63QCKMVUFUYA23CWBGEXOCCPMYIFBFCGBI4FRAV3NE4DPX264QYHR) |

---

## Quick Start

> **The proprietary native engine is closed-source and not included in this repository.**
> To run CrawlCipher, download the pre-packaged release which includes the compiled engine binary.

**[Download from Releases](https://github.com/rvoidex7/CrawlCipher/releases)**

Extract the archive and run the executable directly — no build step required.

---

## Project Description

CrawlCipher is built around the concept of **Trustless Session Verification**. It ensures that sessions cannot be faked, pre-simulated, or manipulated by the client.

### 1. Entropy from Block Hash (Anti-Simulation)
To prevent pre-calculation of optimal paths using known RNG seeds, the system initializes its core using the **latest Stellar Ledger Hash**.
- Upon starting a session, the Rust client calls the Horizon API.
- The fetched block hash is parsed into an `i64` integer and passed to the proprietary Native Engine via FFI.
- The session becomes inherently unpredictable yet completely deterministic given that specific seed.

### 2. Session Lock Mechanism (Soroban Smart Contract)
To prevent double-spending of NFT-based in-session items, a **Soroban Smart Contract** is used.
- **Pre-Session:** The Rust TUI invokes `lock_session` on the Stellar Testnet, temporarily locking the equipped loadout.
- **Post-Session:** Once the session ends, `unlock_session` is called, releasing the assets and recording the final result hash.

### 3. Proof of Execution (Fraud Proofing)
- **Input Logging:** The Native Engine records every keystroke and its exact tick during the session.
- **Session Hash:** At the end of a session, the engine serializes `[Seed + Config + Input Log + Secret Salt]` and runs it through SHA-256.
- **Verification:** This hash is submitted to the blockchain. A validator node can re-run the Input Log against the deterministic engine to mathematically verify the session is legitimate — similar to Optimistic Rollups.

### 4. Public On-Chain Profile
User statistics (Lifetime Kills, Max Length, Sessions Played) are written directly to the Stellar ledger using **Account Data Entries**, providing a verifiable and permanent public record.

---

## Architecture

```
CrawlCipher/
├── CrawlCipher.Tui/          # Rust TUI frontend (ratatui)
├── smart-contracts/
│   └── session-lock/         # Soroban smart contract (Rust/WASM)
│       └── src/lib.rs        # lock_session / unlock_session / get_locked_assets
├── core-binaries/            # Proprietary native engine (.so / .dll)
├── deploy_contract.sh        # Deploy script for Stellar Testnet
└── install_stellar.sh        # Stellar CLI installer
```

---

## Smart Contract: session-lock

**Source:** `smart-contracts/session-lock/src/lib.rs`

| Function | Description |
|---|---|
| `lock_session(player, assets)` | Locks a list of asset IDs for a player's active session |
| `unlock_session(player, game_hash)` | Unlocks the session and records the result hash |
| `get_locked_assets(player)` | Returns the currently locked assets for a player |

All functions require the player's signature via `player.require_auth()`.

### Interact with the Deployed Contract

```bash
# Lock a session
stellar contract invoke \
  --id CBW63QCKMVUFUYA23CWBGEXOCCPMYIFBFCGBI4FRAV3NE4DPX264QYHR \
  --source YOUR_SECRET_KEY \
  --network testnet \
  -- lock_session \
  --player YOUR_PUBLIC_KEY \
  --assets '["sword_001","shield_002"]'

# Check locked assets
stellar contract invoke \
  --id CBW63QCKMVUFUYA23CWBGEXOCCPMYIFBFCGBI4FRAV3NE4DPX264QYHR \
  --source YOUR_SECRET_KEY \
  --network testnet \
  -- get_locked_assets \
  --player YOUR_PUBLIC_KEY

# Unlock session
stellar contract invoke \
  --id CBW63QCKMVUFUYA23CWBGEXOCCPMYIFBFCGBI4FRAV3NE4DPX264QYHR \
  --source YOUR_SECRET_KEY \
  --network testnet \
  -- unlock_session \
  --player YOUR_PUBLIC_KEY \
  --game_hash "sha256-hash-of-session"
```

---

## Building from Source

> For developers who want to compile the Rust frontend themselves.
> The proprietary engine binary must still be obtained from the [Releases](https://github.com/rvoidex7/CrawlCipher/releases) page and placed in `core-binaries/` before building.
> Full instructions: [docs/BUILD_INSTRUCTIONS.md](docs/BUILD_INSTRUCTIONS.md)

### Android ARM64 prototype

An experimental Android build script is available for developers with .NET SDK 10, Rust/Cargo, and Android NDK `28.2.13676358`:

```bash
./dev-build-android.sh
```

It builds the Rust TUI as an Android ARM64 executable and the C# engine as a NativeAOT shared library. The output folder `output/android/` contains:

- `crawlcipher` — Android ARM64 executable
- `libCrawlCipher.Core.so` — NativeAOT engine loaded by the executable
- `run.sh` — launcher that sets the library search path and runs `crawlcipher`

Copy the output folder to an Android shell environment and run `./run.sh`. These outputs do not match the wrapper's current Rust shared-library integration and cannot be copied into its `jniLibs` directory as-is. This NativeAOT Android path is an experimental prototype, separate from the normal Linux development/build flow; a successful build does not guarantee runtime compatibility on every Android device.

---

## Versioning & Git Tagging System

CrawlCipher uses a dual-layer versioning scheme to support both end-users and developers working on specific components.

### 1. Release Version (For Players/End-Users)
Players can download fully compiled, ready-to-run releases from the **[Releases](https://github.com/rvoidex7/CrawlCipher/releases)** page.
*   Release versions follow standard SemVer format (e.g., `vX.Y.Z`).
*   The current base release version is **`v0.2.0`**.

### 2. Developer Tags (For Component-Level Versioning)
Developers working on individual subsystems can track and version components independently. Each component has its own SemVer tags prefixed by the component name:
*   **TUI Frontend (`CrawlCipher.Tui`):** Tags follow the format `tui-vX.Y.Z` (e.g., `tui-v0.2.0`).
*   **Core Engine (`CrawlCipher.Core`):** Tags follow the format `core-vX.Y.Z` (e.g., `core-v0.2.0`).
*   **Smart Contracts (`session-lock`):** Tags follow the format `contract-vX.Y.Z` (e.g., `contract-v0.2.0`).

Only components with code changes will have their version bumped in a subsequent tag.

---

## License

- The Rust TUI (Frontend) and Soroban Smart Contracts are licensed under the **Apache License 2.0**.
- The Pre-compiled Native Engine binaries (`core-binaries/`) are **Proprietary and All Rights Reserved**.

See the `LICENSE` file for details.
