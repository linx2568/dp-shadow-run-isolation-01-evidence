# DP-SHADOW-RUN-ISOLATION-01 evidence

Evidence bundle for the local source task **DP-SHADOW-RUN-ISOLATION-01 — Shadow
运行记录隔离与历史账本归档**. Public only so the reviewer can read the files
without access to the development machine. Nothing here is deployed; no SSH, no
VPS access, no unit restart, no live order, no credential material.

## Scope

| item | value |
| --- | --- |
| repository | `D:\dev\projects\deep-prediction` (local working tree) |
| HEAD | `af7eaa08c3b99247fe9927ec971bd3ed86daee04` |
| branch | `main`, ahead 34, behind 0 |
| committed / pushed | false / false (main project untouched) |
| deployed | false — no SSH, no VPS, no unit restart |
| Kill Switch | unchanged |
| credentials | none loaded; `session-key.json` payload excluded from archive |

## Contents

| path | description |
| --- | --- |
| `evidence/DP-SHADOW-RUN-ISOLATION-01-REPORT.md` | Full report (A–I sections, [已实测]/[未验证] markers) |
| `MANIFEST.json` | Per-file bytes / SHA256 / evidence level |
| `VERIFICATION.json` | Test, inventory and archive verification summary |
| `evidence/run_id.rs` | New core module: run identity, manifest, guard |
| `evidence/code-delta-excerpts.md` | Wiring excerpts for shadow.rs / shadow_ledger.rs / main.rs |
| `evidence/core_test_isolation.log` | Core serial test run: 828 passed / 0 failed / 7 ignored |
| `evidence/desktop_test_isolation.log` | Desktop serial test run: 153 passed / 0 failed / 1 ignored |
| `evidence/boundary_inventory.json` | Per-file boundary classification (bytes, embedded times, SHA256) |
| `evidence/archive_verification.json` | Offline archive copy + gzip restore hash verification |
| `evidence/sample-legacy-*` | Real legacy local samples (bytes untouched) |
| `evidence/sample-new-*` | MOCK shape samples only; not real production records |

## Boundary

Local test pass means the isolation mechanism is ready for **deployment
evaluation**, not that production deployment is authorized. Production deploy,
restart, legacy-file move or cleanup require explicit master approval.
