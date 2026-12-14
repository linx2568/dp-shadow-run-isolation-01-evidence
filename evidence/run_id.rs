//! Per-process Shadow run identity and isolated ledger directories.
//!
//! DP-SHADOW-RUN-ISOLATION-01: every Shadow process start mints a fresh
//! [`RunIdentity`] and an independent `runs/<run_id>/` directory. New records
//! carry the current `run_id`, writes are checked against the on-disk manifest,
//! and a crash restart mints a brand-new run instead of reusing the unfinished
//! one. There is no shared public ledger the writer can fall back to: if the
//! run directory or manifest cannot be created, the runner returns `Err`.
//!
//! This module records provenance only. It never reads or replays another run's
//! records, and it does not merge cohorts.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::SCHEMA_VERSION;

/// Hash the canonical config/strategy string to the 12-hex digest prefix used
/// in manifests. The canonical string is built by the caller from the actual
/// running config, never from a directory name.
pub fn hash12(canonical: &str) -> String {
    hex::encode(Sha256::digest(canonical.as_bytes()))[..12].to_string()
}

/// Collected provenance for one process run.
///
/// `git_commit` / `source_dirty` come from the build environment (or their
/// absence). When the commit cannot be confirmed the value is the literal
/// `"unknown"` rather than a guess; `source_dirty` is `None` when unconfirmed.
#[derive(Debug, Clone)]
pub struct RunIdentity {
    pub run_id: String,
    pub binary_sha256: Option<String>,
    pub git_commit: String,
    pub source_dirty: Option<bool>,
    pub strategy_version: String,
    pub config_hash: String,
}

/// On-disk manifest for one run directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunManifest {
    pub run_id: String,
    pub binary_sha256: Option<String>,
    pub git_commit: String,
    pub source_dirty: Option<bool>,
    pub strategy_version: String,
    pub config_hash: String,
    pub schema_version: u32,
    pub started_at: String,
    pub ended_at: Option<String>,
    /// `running` while the process is alive; `completed` after a clean stop.
    /// A crash leaves this `running` with `ended_at: null`; the next process
    /// never reuses the directory.
    pub status: String,
}

fn iso(now_ms: i64) -> String {
    let dt = Utc
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(|| Utc.timestamp_opt(0, 0).unwrap());
    dt.to_rfc3339()
}

/// Mint a run id for this process. The id is per process start: two consecutive
/// launches — same binary, same strategy, same config — always disagree, and a
/// crash restart never recycles an unfinished id.
pub fn new_run_id(now_ms: i64) -> String {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let nanos = since.as_nanos();
    let mut h = Sha256::new();
    h.update(nanos.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(now_ms.to_le_bytes());
    let digest = hex::encode(h.finalize());
    let stamp = Utc
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(|| Utc.timestamp_opt(0, 0).unwrap());
    format!("{}-{}", stamp.format("%Y%m%d-%H%M%S"), &digest[..12])
}

/// SHA256 of the actually executing binary (`current_exe`). `None` when the
/// executable cannot be read; the manifest then records `null` instead of a
/// fabricated digest.
fn collect_binary_sha256() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let bytes = std::fs::read(exe).ok()?;
    Some(hex::encode(Sha256::digest(bytes)))
}

/// Resolve the source commit from the build-provided `DP_GIT_COMMIT` env var.
/// Absent/empty means `unknown` — the commit is never inferred from the folder.
fn collect_git_commit() -> String {
    match std::env::var("DP_GIT_COMMIT") {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => "unknown".to_string(),
    }
}

/// Resolve the dirty-tree flag from `DP_SOURCE_DIRTY`. Unparseable/absent means
/// `None` (unconfirmed), not a default `false`.
fn collect_source_dirty() -> Option<bool> {
    match std::env::var("DP_SOURCE_DIRTY") {
        Ok(v) => match v.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        Err(_) => None,
    }
}

/// Collect the identity from the actual running state.
///
/// `strategy_canonical` covers the signal-generation spec; `config_canonical`
/// covers the full run configuration (stake, losses, delays, feeds, settlement
/// mode). Two runs that differ only in stake share the strategy version but
/// differ in config hash.
pub fn collect_identity(
    strategy_canonical: &str,
    config_canonical: &str,
    now_ms: i64,
) -> RunIdentity {
    RunIdentity {
        run_id: new_run_id(now_ms),
        binary_sha256: collect_binary_sha256(),
        git_commit: collect_git_commit(),
        source_dirty: collect_source_dirty(),
        strategy_version: format!("twap-fair-{}", hash12(strategy_canonical)),
        config_hash: hash12(config_canonical),
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("tmp");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    std::fs::write(&tmp_path, bytes)
        .with_context(|| format!("writing temp file {}", tmp_path.display()))?;
    std::fs::rename(&tmp_path, path)
        .with_context(|| format!("renaming {} -> {}", tmp_path.display(), path.display()))?;
    Ok(())
}

/// Owned identity guard for one run directory. Writes go only through this
/// guard's directory; the manifest is re-read and matched before each write.
pub struct RunGuard {
    run_id: String,
    dir: PathBuf,
}

impl RunGuard {
    /// Create a fresh `runs/<run_id>/` directory and write its manifest.
    ///
    /// There is no fallback to a shared public ledger: directory or manifest
    /// creation failure returns `Err` and the runner refuses to start.
    pub fn create(base: &Path, identity: RunIdentity, now_ms: i64) -> Result<Self> {
        let dir = base.join("runs").join(&identity.run_id);
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("creating run dir {}", dir.display()))?;

        let manifest = RunManifest {
            run_id: identity.run_id.clone(),
            binary_sha256: identity.binary_sha256,
            git_commit: identity.git_commit,
            source_dirty: identity.source_dirty,
            strategy_version: identity.strategy_version,
            config_hash: identity.config_hash,
            schema_version: SCHEMA_VERSION,
            started_at: iso(now_ms),
            ended_at: None,
            status: "running".to_string(),
        };
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        atomic_write(&dir.join("manifest.json"), &bytes)?;

        // Re-read the manifest we just wrote: the on-disk identity must match
        // the in-memory one before any record is allowed in.
        let guard = Self {
            run_id: identity.run_id,
            dir,
        };
        guard.verify()?;
        Ok(guard)
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn trades_path(&self) -> PathBuf {
        self.dir.join("shadow_trades.jsonl")
    }

    pub fn state_path(&self) -> PathBuf {
        self.dir.join("shadow_state.json")
    }

    pub fn status_path(&self) -> PathBuf {
        self.dir.join("shadow_status.json")
    }

    /// Re-read the manifest and confirm its `run_id` matches this guard.
    ///
    /// Missing manifest, unparseable manifest, or a mismatched run id all fail
    /// closed: the caller must refuse the write rather than append to another
    /// run's directory.
    pub fn verify(&self) -> Result<()> {
        let path = self.dir.join("manifest.json");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading manifest {}", path.display()))?;
        let manifest: RunManifest = serde_json::from_str(&text)
            .with_context(|| format!("parsing manifest {}", path.display()))?;
        if manifest.run_id != self.run_id {
            bail!(
                "manifest run_id {} does not match current run {} in {}",
                manifest.run_id,
                self.run_id,
                self.dir.display()
            );
        }
        Ok(())
    }

    /// Mark the run cleanly ended. A crash never calls this; the manifest keeps
    /// `status: running` and `ended_at: null` for the next run to audit.
    pub fn finish(&self, now_ms: i64, status: &str) -> Result<()> {
        let path = self.dir.join("manifest.json");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading manifest {}", path.display()))?;
        let mut manifest: RunManifest = serde_json::from_str(&text)
            .with_context(|| format!("parsing manifest {}", path.display()))?;
        if manifest.run_id != self.run_id {
            bail!(
                "manifest run_id {} does not match current run {}",
                manifest.run_id,
                self.run_id
            );
        }
        manifest.ended_at = Some(iso(now_ms));
        manifest.status = status.to_string();
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        atomic_write(&path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn canonical_pair() -> (String, String) {
        (
            "twap_fair|t_start=240|t_end=294".to_string(),
            "strategy=twap_fair|stake=1.00|delays=250,1000".to_string(),
        )
    }

    #[test]
    fn two_starts_mint_distinct_run_ids() {
        let first = new_run_id(1_797_231_787_000);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let second = new_run_id(1_797_231_787_000);
        assert_ne!(first, second);
    }

    #[test]
    fn guard_creates_manifest_and_round_trips_identity() {
        let dir = tempdir().unwrap();
        let now = 1_797_231_787_000;
        let (s, c) = canonical_pair();
        let identity = collect_identity(&s, &c, now);
        let guard = RunGuard::create(dir.path(), identity, now).unwrap();

        guard.verify().unwrap();
        let manifest_path = guard.dir().join("manifest.json");
        let text = std::fs::read_to_string(manifest_path).unwrap();
        let manifest: RunManifest = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest.run_id, guard.run_id());
        assert_eq!(manifest.schema_version, SCHEMA_VERSION);
        assert_eq!(manifest.status, "running");
        assert!(manifest.ended_at.is_none());
        assert!(manifest.binary_sha256.is_some());
        assert_eq!(manifest.git_commit, "unknown");
    }

    #[test]
    fn finish_updates_ended_at_and_status() {
        let dir = tempdir().unwrap();
        let now = 1_797_231_787_000;
        let (s, c) = canonical_pair();
        let identity = collect_identity(&s, &c, now);
        let guard = RunGuard::create(dir.path(), identity, now).unwrap();
        guard.finish(now + 5_000, "completed").unwrap();

        let text = std::fs::read_to_string(guard.dir().join("manifest.json")).unwrap();
        let manifest: RunManifest = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest.status, "completed");
        assert!(manifest.ended_at.is_some());
    }

    #[test]
    fn mismatched_manifest_fails_closed() {
        let dir = tempdir().unwrap();
        let now = 1_797_231_787_000;
        let (s, c) = canonical_pair();
        let identity = collect_identity(&s, &c, now);
        let guard = RunGuard::create(dir.path(), identity, now).unwrap();

        // Corrupt the manifest's run id on disk.
        let path = guard.dir().join("manifest.json");
        let mut manifest: RunManifest =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        manifest.run_id = "other-run-id".to_string();
        std::fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();

        assert!(guard.verify().is_err());
    }

    #[test]
    fn different_configs_differ_in_config_hash_but_share_strategy_label_prefix() {
        let now = 1_797_231_787_000;
        let strategy = "twap_fair|t_start=240".to_string();
        let a = collect_identity(&strategy, "stake=1.00", now);
        let b = collect_identity(&strategy, "stake=2.00", now);
        assert_eq!(a.strategy_version, b.strategy_version);
        assert_ne!(a.config_hash, b.config_hash);
    }
}
