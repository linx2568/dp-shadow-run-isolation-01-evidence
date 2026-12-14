# DP-SHADOW-RUN-ISOLATION-01 code delta excerpts

Line ranges are from the local working tree at HEAD
`af7eaa08c3b99247fe9927ec971bd3ed86daee04`. Full new module:
`evidence/run_id.rs`. Excerpts below show the wiring only; symbol names are
authoritative if line numbers drift in a later batch.

## crates/core/src/shadow.rs

### Strategy/config canonical strings (provenance hashes)
```rust
// 2519 strategy_canonical(): signal-generation spec only → strategy_version
// 2537 config_canonical(): full run config (stake, loss cap, delays, feeds, settlement) → config_hash
```

### Record carries its own run id (optional, back-compat)
```rust
// 2946
/// Run id this record belongs to. `None` for legacy records written before
/// run isolation; a record written under a guard always carries it and the
/// write path refuses a mismatched or missing id.
#[serde(default, skip_serializing_if = "Option::is_none")]
pub run_id: Option<String>,
```

### Engine fields and isolated ledger dir
```rust
// 3671  run: Option<Arc<RunGuard>>,
// 3674  run_dir: Option<PathBuf>,
// 3722  fn ledger_dir(&self) -> &Path {
// 3723      self.run_dir.as_deref().unwrap_or(&self.config.out_dir)
// 3724  }
```

### Per-write identity check (fail-closed, no public-ledger fallback)
```rust
// 3972 fn guard_trade_line(&self, rec: &ShadowTradeRecord) -> Result<String> {
// 3975     match &rec.run_id {
// 3976         Some(rid) if rid == guard.run_id() => {}
// 3978         // foreign run_id => Err
// 3982         // missing run_id under a guard => Err
//     }
// 3992 let line = self.guard_trade_line(rec)?;
// 3994 let path = self.ledger_dir().join(TRADES_FILE);
```

### Persistence worker verifies the embedded run id before appending
```rust
// 6071 fn spawn(run_dir: PathBuf, run_id: String) -> (Self, JoinHandle<()>)
// 6115     let matches = serde_json::from_str::<Value>(&line)
// 6117         .and_then(|v| v.get("run_id")
// 6119             .and_then(|r| r.as_str().map(|s| s == expected_run.as_str())))
// 6121         .unwrap_or(false);
// 6122     if !matches { warn!("persistence: trade run_id mismatch; refusing append") }
// 6128     else { OpenOptions append into run_dir/TRADES_FILE }
```

### Process start: mint identity, create guard, refuse to start on failure
```rust
// 6282 let identity = run_id::collect_identity(
// 6283     &config.strategy_canonical(), &config.config_canonical(), start_ms);
// 6287 let guard = Arc::new(RunGuard::create(&config.out_dir, identity, start_ms)?);
// 6290 engine.run = Some(Arc::clone(&guard));
// 6291 engine.run_dir = Some(guard.dir().to_path_buf());
// 6310 PersistenceHandle::spawn(guard.dir().to_path_buf(), guard.run_id().to_string());
```

## desktop/src/shadow_ledger.rs

### Record cohort labels and legacy bucket
```rust
// 148 pub fn run_label(&self) -> &str
// 153 pub fn is_legacy_mixed(&self) -> bool   // no run id => legacy-mixed
// 321 pub run_id_filter: Option<String>
// 330 pub by_run: BTreeMap<String, usize>    // legacy bucket key "legacy-mixed"
// 332 pub manifest: Option<RunManifestMeta>
// 351 pub fn parse_selected(...)  // filter excludes legacy-mixed and other runs
// 683 pub fn resolve_path()        // DEEP_PREDICTION_SHADOW_RUN_ID selects runs/<id>/
```

## desktop/src/main.rs

```rust
// 582 let run_filter = env::var("DEEP_PREDICTION_SHADOW_RUN_ID")...
// 586 let manifest = path.parent().and_then(shadow_ledger::read_manifest);
// 587 ShadowLedger::parse_selected(path, source, &text, now, run_filter, manifest)
```
