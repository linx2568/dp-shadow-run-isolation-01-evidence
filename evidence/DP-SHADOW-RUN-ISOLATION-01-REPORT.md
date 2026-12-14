# DP-SHADOW-RUN-ISOLATION-01 — Shadow 运行记录隔离与历史账本归档

- 日期：2026-12-14（Asia/Shanghai）
- 仓库：`D:\dev\projects\deep-prediction`，HEAD `af7eaa08c3b99247fe9927ec971bd3ed86daee04`，branch `main`，ahead 34 / behind 0
- 性质：**本地源码 + 离线盘点 + 离线归档校验**。未 SSH、未访问生产 VPS、未停止/重启 `dp-shadow`、未部署新版本、未启用 `dp-live`、未改动 Kill Switch、未加载交易凭据、未提交/取消真实订单、未改信号/成交价/手续费/PnL 公式、未 add/commit/push 主项目、未全仓 fmt、未删除任何历史原始记录。
- 边界：本地测试通过仅代表隔离机制具备**进入部署评估**的条件；不构成生产部署授权。生产部署、重启、旧文件移动或清理均需主控另行明确批准。

## 0. 结论

| 项 | 结果 | 证据等级 |
| --- | --- | --- |
| Core 库串行测试 | **828 passed / 0 failed / 7 ignored**，207.20 s（`--test-threads=1`） | [已实测] |
| Desktop 串行测试 | **153 passed / 0 failed / 1 ignored**，6.09 s | [已实测] |
| 本轮新增测试 | Core 10（`run_id` 5 + `shadow` 5）、Desktop 3（ledger 隔离） | [已实测] |
| 本地非 parquet 历史盘点 | 5899 文件 / 2,204,419 B；5898 legacy-before，1 unknown | [已实测] |
| 离线归档（本地、VPS 之外） | 5898 文件 / 2,203,770 B；副本哈希不一致 **0**；gzip 解压恢复逐文件比对不一致 **0** | [已实测] |
| 真实 Shadow 账本（state/status/trades.jsonl） | **本地缺失**，位于生产 VPS；按工单约束未自行 SSH，列入缺口 | [未验证] |
| `cargo run -- gate` | 未运行：本轮未触碰 read/write/compact/storage/reader 谓词 | [未验证] |
| 生产 VPS 热数据占用/可清理空间 | 未读取（不可访问），仅在 §I 列出待授权事项 | [未验证] |

一句话：**从下一个 Shadow 进程启动起，每次运行生成独立 run_id 与 `runs/<run_id>/` 目录，manifest 绑定实际二进制/源码/策略/配置/格式版本；每条记录内嵌 run_id 并在写入前做身份校验，身份不符 fail-closed、不回退公共账本；分析入口默认按指定 run 隔离，legacy-mixed 不并入新版统计。** 历史账本冻结在原地，本地离线副本已哈希校验；生产账本与 VPS 归档仍待主控授权后补做。

---

## A. 现有 Shadow 账本与写入路径盘点

### A.1 账本文件（生产口径）

| 文件 | 内容 | 写入方 | 读取方 |
| --- | --- | --- | --- |
| `shadow_state.json` | 暖启锚点、历史统计（暖机状态） | `crates/core/src/shadow.rs`（`load_persisted` / `save_state_atomic` / persistence worker） | 同引擎暖启；桌面端不读取 |
| `shadow_status.json` | 运行计数器、轨迹摘要 | `shadow.rs`（`save_status_atomic`） | `desktop/src/views_monitor.rs`、`crates/core/src/vps_monitor.rs`（只读探针） |
| `shadow_trades.jsonl` | 决策 / 模拟成交 / 成交后结算记录（`ShadowTradeRecord`） | `shadow.rs`（`append_trade_jsonl` / persistence worker） | `desktop/src/shadow_ledger.rs`（只读 cohort 解析） |

- 文件名常量：`shadow.rs:56-58`（`STATE_FILE` / `STATUS_FILE` / `TRADES_FILE`）。
- CLI 装配：`crates/cli/src/main.rs:555-557`，`--out-dir` 默认 `./shadow`；`main.rs:1429-1448` 构造 `ShadowConfig` 并调用 `shadow::run`。
- 仓库内唯一写入这三个文件的代码路径是 `shadow.rs`；`vps_monitor.rs`、`views_shadow.rs`、`views_monitor.rs` 均为只读。`execution/live_runner.rs:167` 注释明确两个运行者不得共享同一份 `shadow_state.json`。

### A.2 本地实测盘点（`data/` 下非 parquet 研究/账本材料）

| 类别 | 文件数 | 字节 | 内嵌时间范围（行内字段，非 mtime/行号） | 归属 |
| --- | --- | --- | --- | --- |
| labels（JSON 标签） | 5894 | 2,072,290 B | 2026-11-18 17:00:00 UTC … 2026-11-29 01:53:11 UTC | legacy-before |
| `paper-orders.db`（paper-execution 特征门数据） | 1 | 86,016 B | orders 28 / transitions 196 / fills 28；2026-12-09 11:03:50 … 11:21:17 +08 | legacy-before（与 Shadow cohort 分开标注） |
| `paper-smoke.db`（空表） | 1 | 45,056 B | 三表均 0 行，无行内时间可判 | **unknown** |
| `paper-kill-switch.json` | 1 | 203 B | `engaged_ms` 1796788106514 | legacy-before |
| `paper-kill-switch.log`（NDJSON） | 1 | 205 B | 2 条：1796788106514 / 1796788114099 | legacy-before |
| `session-key.json`（凭据材料） | 1 | 649 B | `issued_at` 1796807997 | **凭据，不复制载荷、不纳入归档** |
| parquet 录音归档（book/ref） | 867 | 3,630,807,999 B（≈3.63 GB） | 路径日期 2026-11-18 … 11-28 | **不属 Shadow 账本范围，本轮未做行级读取、未归档** |

- 归属字段：labels 用 `window_start_ms`/`written_at_ms`；sqlite 用 `created_at_ms`；NDJSON 用 `at_ms`；凭据用 `issued_at`。
- 截止边界：`2026-12-14T15:03:07+08:00`（CUTOFF_MS=1797231787000）。早于归 legacy；等于/晚于不归旧集；时间不足判为 unknown，不推断。
- 版本可追溯性：本地这些历史材料**均无程序版本 / 策略版本 / 配置标识**，按工单统一归为 `legacy-mixed`；能由内嵌时间确认时间先后，但不能确认产生它们的二进制或策略版本。
- 完整逐文件清单（字节 / 行内首末时间 / SHA256 / 归属）：`evidence/boundary_inventory.json`。

### A.3 写入行为现状（改造前）

- 改造前所有运行向同一个 `--out-dir` 下的三个文件追加/覆盖；`shadow_trades.jsonl` 持续追加，`shadow_state.json` / `shadow_status.json` 原子覆盖。
- 无任何 run 身份字段；无法从一条历史记录回答"由哪个二进制、哪套策略、哪份配置产生"。

---

## B. 旧版本截止边界与数据清单

- 边界时刻：**2026-12-14T15:03:07+08:00**（Asia/Shanghai）。
- 归属规则：使用现有可靠时间字段；不按文件行号或 mtime 猜测；字段不足以区分标 `unknown`；保留原始时间字段与原始字节，不重写旧记录制造归属。
- 本地清单结果：5898 条 legacy-before、1 条 unknown（空表 `paper-smoke.db`）；凭据 1 条排除；parquet 867 文件不纳入本轮 Shadow 账本归档。
- 该时间点仅是历史数据归档边界，**不代表自动授权停止、重启或部署生产进程**。

---

## C. 旧账本冻结、备份与归档（离线，已校验）

### C.1 冻结原则

- 原始旧文件保持原样：不追加、不格式转换、不覆盖、不删除、不清空、不重写。
- 归档在生产 VPS **之外**的本地磁盘完成；唯一备份不放在生产 VPS。
- 验证成功之前不清理任何原始文件；本轮不删除生产数据，只在 §I 报告待授权事项。

### C.2 归档结构（离线副本）

```
archive/legacy-mixed/
└── data/...（与原始相对路径一致的逐字节副本）
archive/legacy-mixed.tar.gz        # 第二份独立 gzip 副本
archive_verification.json          # 逐文件字节/SHA256/记录数/解析/首末时间/哈希比对
```

### C.3 校验结果 [已实测]

| 检查 | 结果 |
| --- | --- |
| 归档文件数 | 5898（排除凭据 1） |
| 归档字节 | 2,203,770 B |
| 副本 SHA256 与冻结清单不一致 | **0** |
| gzip 解压恢复后逐文件 SHA256 不一致 | **0** |
| JSON / JSONL 解析 | 全部 `parse_ok=true`；NDJSON 2 条、labels 5894、sqlite 2 |
| 记录计数 | labels 各 1 条；NDJSON 2 条；`paper-orders.db` orders 28 / transitions 196 / fills 28；`paper-smoke.db` 0 |
| 凭据载荷 | `session-key.json` 未复制（仅在清单中标注排除原因） |
| 资源占用 | Python worker 峰值 Job 内存 ≈29.3 MiB（small profile，安全入口） |

### C.4 尚未归档 / 尚未验证 / 无法确认

- **生产 Shadow 账本**（`shadow_state.json` / `shadow_status.json` / `shadow_trades.jsonl`，位于 VPS `/var/lib/deep-prediction-shadow/`）：本地无副本，本轮**未冻结、未哈希、未归档**。需主控另行授权访问 VPS 后，按同一"冻结 → 备份 → 哈希验证 → 归档"流程补做。
- 3.63 GB parquet book/ref 归档：不属 Shadow 账本，本轮未读取、未归档；是否纳入历史归档由主控决定。
- 本地第二份"相互独立"副本目前为同机不同目录（目录副本 + gzip tarball）；跨机/异地第二副本需主控授权存储位置后再落。

---

## D. run_id 与 Manifest 实现（新模块 `crates/core/src/run_id.rs`）

### D.1 run_id

- 每次进程启动 `new_run_id(now_ms)` 生成 `YYYYMMDD-HHMMSS-12hex`；12hex 来自 nanos + pid + now_ms 的 SHA256 前缀。
- 连续两次启动（同二进制、同策略、同配置）id 必不同；崩溃重启不复用未完成 run。
- 测试：`two_starts_mint_distinct_run_ids`。

### D.2 Manifest 字段（`RunManifest`，`schema_version` 取 `crate::SCHEMA_VERSION = 1`）

| 字段 | 来源 | 缺失/无法确认时 |
| --- | --- | --- |
| `run_id` | 本次进程新铸 | — |
| `binary_sha256` | `std::env::current_exe()` 实际执行二进制读取后算 SHA256 | 读不到记 `null`，不编造 |
| `git_commit` | 构建注入环境变量 `DP_GIT_COMMIT` | 缺省字面量 `"unknown"`，不从文件夹名推断 |
| `source_dirty` | `DP_SOURCE_DIRTY`（true/1 / false/0） | 无法解析记 `null`（未确认），不默认 false |
| `strategy_version` | 信号生成规格 canonical 串 → `twap-fair-<12hex>` | — |
| `config_hash` | 全量运行配置 canonical 串（stake、loss cap、delays、feed、settlement）→ `<12hex>` | — |
| `started_at` / `ended_at` / `status` | 启动时刻；干净停止写 `completed` + `ended_at`；崩溃停留 `running` + `ended_at: null` | — |

- `strategy_canonical`（`shadow.rs:2519`）只覆盖信号规格；`config_canonical`（`shadow.rs:2537`）覆盖全量配置。仅改 stake 的两次运行：`strategy_version` 相同、`config_hash` 不同（测试 `different_configs_differ_in_config_hash_but_share_strategy_label_prefix`）。
- 目录创建与 manifest 写入失败：`RunGuard::create` 返回 `Err`，runner 拒绝启动，**不存在回退公共账本的路径**。
- 写入前 `verify()` 重读 manifest 比对 run_id；manifest 缺失、损坏、run_id 不一致全部 fail-closed（测试 `mismatched_manifest_fails_closed`）。
- 干净结束 `finish(now, "completed")` 回写 `ended_at`/`status`，并再次校验身份（测试 `finish_updates_ended_at_and_status`、`manifest_finish_marks_completed_and_keeps_run_id`）。

### D.3 目录约定

```
<out-dir>/runs/<run_id>/
├── manifest.json
├── shadow_state.json
├── shadow_status.json
└── shadow_trades.jsonl
```

目录名/文件名沿用既有三账本文件名，未强行照搬示例结构。

---

## E. 新运行独立目录与记录关联

### E.1 引擎接线（`shadow.rs`）

- `ShadowEngine` 新增 `run: Option<Arc<RunGuard>>`、`run_dir: Option<PathBuf>`；`ledger_dir()` 有 run_dir 时用隔离目录，测试引擎回退 `config.out_dir`（`shadow.rs:3671-3723`）。
- `run_with_sink` 启动：`collect_identity` → `RunGuard::create` → 挂到 engine（`shadow.rs:6282-6291`）；持久化 worker 以 `(run_dir, run_id)` 启动（`shadow.rs:6310`）。
- `load_persisted` / `save_state_atomic` / `save_status_atomic` / `append_trade_jsonl` 全部改走 `ledger_dir()`，即新 run 目录。

### E.2 记录内嵌 run_id

- `ShadowTradeRecord.run_id: Option<String>`（`#[serde(default, skip_serializing_if = "Option::is_none")]`）：旧记录无此字段仍可解析；guard 下写出的记录必带 run_id。
- 写入前 `guard_trade_line`（`shadow.rs:3972`）：记录 run_id 缺失或与当前 guard 不一致 → `Err`，不写盘。
- 持久化 worker 落盘前再次解析 JSONL 比对内嵌 run_id（`shadow.rs:6115-6127`）；不一致丢弃并告警，不追加到别的 run 文件。
- 三处 enqueue 路径（`shadow.rs:6482 / 6494 / 6630`）均改走 `guard_trade_line`。

### E.3 身份校验矩阵（fail-closed）

| 场景 | 行为 |
| --- | --- |
| 当前 run 与目标目录不一致 | 拒绝写入（`guard_trade_line` / worker 双层校验） |
| Manifest 缺失 / 损坏 / 身份不匹配 | `verify()` 返回 `Err`，拒绝写入 |
| Manifest 创建失败 | `create` 返回 `Err`，runner 不启动，无公共账本回退 |
| 新运行写旧运行目录 | 路径隔离：写路径只来自 guard.dir()，旧目录不可达 |
| 崩溃后再启动 | 新铸 run_id，新建目录；旧 manifest 停留 `running`，不复用 |
| 记录 run_id 与 manifest 不一致 | 拒绝；记录不落地 |

### E.4 兼容性 / schema 变化

- 记录层新增可选字段 `run_id`，旧格式记录反序列化不受影响；`schema_version` 未升档（仍为 1），因为新字段缺失语义被明确定义为 legacy。manifest 是新文件，不影响旧记录读取。

---

## F. 分析工具按 run 隔离（`desktop/src/shadow_ledger.rs`、`main.rs`）

- `ShadowRecord` 新增 `run_id`；`run_label()` / `is_legacy_mixed()`：无 id 归桶 `legacy-mixed`。
- `RunManifestMeta` + `read_manifest(dir)`：读取 run 目录旁 manifest，溯源信息上屏；manifest 缺失标 `unknown`（测试 `absent_manifest_reports_unknown_provenance`）。
- `ShadowLedger` 新增 `run_id_filter`、`legacy_mixed_lines`、`other_run_lines`、`by_run: BTreeMap<String, usize>`、`manifest`。
- `parse_selected(...)`：有 filter 时只收该 run 记录；legacy-mixed 与其他 run 计数但排除出聚合；无 filter 保留原有物理行号 cohort 行为（向后兼容）。
- `resolve_path()`：`DEEP_PREDICTION_SHADOW_RUN_ID` 选定 `runs/<id>/shadow_trades.jsonl`；候选 base：`repo/shadow`、`repo/data/shadow`、`repo/data`。
- `main.rs::refresh_shadow_ledger`：读环境变量 filter，读父目录 manifest，带 filter 调 `parse_selected`。
- 汇总结果输出 run_id 与版本信息；不同 `strategy_version` 不默认合并，不同 `config_hash` 明确区分；`legacy-mixed` 默认不计入新版统计。
- 测试：`run_filter_selects_only_the_named_run_and_excludes_others`、`manifest_provenance_is_surfaced_on_the_ledger`。

---

## G. 测试真实输出

### G.1 Core（`evidence/core_test_isolation.log`）

```
test result: ok. 828 passed; 0 failed; 7 ignored; 0 measured; 0 filtered out; finished in 207.20s
```

本轮新增（全部 ok）：

```
run_id::tests::two_starts_mint_distinct_run_ids
run_id::tests::guard_creates_manifest_and_round_trips_identity
run_id::tests::finish_updates_ended_at_and_status
run_id::tests::mismatched_manifest_fails_closed
run_id::tests::different_configs_differ_in_config_hash_but_share_strategy_label_prefix
shadow::tests::run_isolation_records_land_in_their_own_run_dir_and_match_manifest
shadow::tests::record_with_foreign_run_id_is_refused_closed
shadow::tests::record_without_run_id_is_refused_under_a_guard
shadow::tests::two_starts_mint_distinct_runs_and_directories
shadow::tests::manifest_finish_marks_completed_and_keeps_run_id
```

### G.2 Desktop（`evidence/desktop_test_isolation.log`）

```
test result: ok. 153 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 6.09s
```

本轮新增（全部 ok）：

```
shadow_ledger::tests::run_filter_selects_only_the_named_run_and_excludes_others
shadow_ledger::tests::absent_manifest_reports_unknown_provenance
shadow_ledger::tests::manifest_provenance_is_surfaced_on_the_ledger
```

### G.3 工单 §七 对照

| 要求 | 覆盖 | 证据 |
| --- | --- | --- |
| 同一二进制连续启动两次 → 两个不同 run | ✅ | `two_starts_mint_distinct_run_ids` / `two_starts_mint_distinct_runs_and_directories` |
| 同策略不同配置可区分 | ✅ | `different_configs_differ_in_config_hash_but_share_strategy_label_prefix` |
| 新运行不追加旧目录 | ✅ | `run_isolation_records_land_in_their_own_run_dir_and_match_manifest` |
| 旧 manifest 身份不一致 → 写入失败 | ✅ | `mismatched_manifest_fails_closed` / `record_with_foreign_run_id_is_refused_closed` |
| Manifest 创建失败不回退公共账本 | ✅ | `RunGuard::create` 失败即 `Err`；代码路径无 fallback（§D.2） |
| 异常退出再启动不复用未完成 run | ✅ | 新铸 id 逻辑 + `two_starts_mint_distinct_runs_and_directories`；崩溃态保留 running |
| 记录 run_id 与目录 manifest 一致 | ✅ | `run_isolation_records_land_in_their_own_run_dir_and_match_manifest` |
| 分析工具只选指定 run，不混入其他版本 | ✅ | `run_filter_selects_only_the_named_run_and_excludes_others` |
| legacy-mixed 不计入新版统计 | ✅ | 同上（legacy/other run 计数排除） |
| 归档恢复逐文件 SHA256 一致 | ✅ | §C.3，0 不一致 |
| 离线测试，未启动真实交易 | ✅ | 全程本地；无凭据、无订单 |

未覆盖/未运行：`cargo run -- gate`、`doctor --network`、fidelity/backtest/sweep 全量对拍（本轮未改 storage/reader/谓词；按 §A 盘点范围未纳入）。

---

## H. 代表性新旧样本（版本不混淆证明）

- 旧样本（真实历史文件，未改字节）：`evidence/sample-legacy-label.json`（labels，无任何版本字段）、`evidence/sample-legacy-killswitch.ndjson`（2 条 NDJSON）。
- 新样本（**MOCK 形状样例**，非真实生产记录；字段形状对齐 `RunManifest` / `ShadowTradeRecord`）：`evidence/sample-new-run-manifest.json`、`evidence/sample-new-record.jsonl`。
- 不混淆判定：旧记录无 `run_id`，进入 `legacy-mixed` 桶、不进新版聚合；新记录 `run_id` 与 manifest 一致，filter 只选该 id；foreign id / 缺失 id 在 guard 下拒绝落地。

---

## I. Git 状态、缺口与开放问题

### I.0 证据交付（GitHub Raw，只读）

- 证据仓库：`https://github.com/linx2568/dp-shadow-run-isolation-01-evidence`
- 固定提交：`f4702beb43f170b0d6ebe4e8b6fb7996364e6eeb`
- Raw 前缀：`https://raw.githubusercontent.com/linx2568/dp-shadow-run-isolation-01-evidence/f4702beb43f170b0d6ebe4e8b6fb7996364e6eeb/`
- 11 个证据文件经 Raw 回源校验：HTTP 200，字节数与 SHA256 与 `MANIFEST.json` 全部一致。

### I.1 Git 状态（本轮未 add/commit/push）

- HEAD `af7eaa08c3b99247fe9927ec971bd3ed86daee04`；`main` ahead 34 / behind 0。
- 工作区含前序批次遗留的 **57 个已跟踪修改 + 173 个未跟踪**文件；本轮未覆盖、未清理这些改动。
- 本轮触及的文件与 SHA256：

| 文件 | SHA256 | 本轮动作 |
| --- | --- | --- |
| `crates/core/src/run_id.rs` | `80A3B3DAD9F45C44F68961E3A1F6338D9083C3F571A2E8A584066AD8AD3DA394` | 新增 |
| `crates/core/src/shadow.rs` | `028FEF8A64A70381939E234FAA0D4F6710A4BCBF8FFB5B0A74DE6879EC46221D` | 修改（run 隔离接线） |
| `crates/core/src/lib.rs` | `3CCAD3A090B84D81ED3A7A9BB383F3E5FD69EE846AAA4EFDEE4EB67ADB758587` | 注册 `pub mod run_id`（其余 mod 行为前序批次） |
| `desktop/src/shadow_ledger.rs` | `C5B5A6596720EFEFE1B97F5A9F8B1C16EFB3334F95F84EF88BF3BC83B2E4D4D2` | 修改（run 隔离解析；文件整体为未跟踪） |
| `desktop/src/main.rs` | `B5AAA576FFDE9BCE9C10A2A47BD02C18B17963080809CDDCAC9900A2AF8AC092` | 修改（ledger filter/manifest 接线） |

### I.2 尚未归档 / 尚未验证 / 无法确认

1. 生产 VPS 上三份真实 Shadow 账本：本地无副本，未冻结/未哈希/未归档（§C.4）。
2. 3.63 GB parquet book/ref 归档：未纳入本轮，未读取校验。
3. 跨机/异地第二归档副本：尚未落；现仅同机目录副本 + gzip tarball。
4. 生产 VPS 热数据占用与可清理空间：未读取，待授权后报告；备份验证成功前不清理原始文件。
5. `git_commit` / `source_dirty` 在无构建期注入时写 `unknown` / `null`：当前实现如此，是否接受需主控确认。

### I.3 开放问题（需主控拍板，现有源码无既定答案）

1. **暖启跨 run 复用**：当前实现新 run 目录为空，`load_persisted` 不从旧 run 吸收历史统计（fail-closed 保守选择）。是否允许新 run 只读继承旧 run 的暖启锚点/历史统计，需主控决定；本轮未实现跨 run 读取。
2. **策略版本标识**：当前 `strategy_version = twap-fair-<规格参数哈希>`；是否改用固定策略标签需主控定。
3. 部署前必须确认：新版本创建全新 run_id 与目录；不会继续写旧账本；旧数据已有经校验的 VPS 外备份。生产部署、重启、旧文件移动/清理均需主控明确批准。

### I.4 严格限制遵守声明

未 SSH、未访 VPS、未停/重启 `dp-shadow`、未部署、未启 `dp-live`、未改 Kill Switch、未加载凭据、未下单/撤单；未改信号、成交价、手续费、PnL/notional/shares 公式；未重审 02B/SAFETY-01；未引入数据库/常驻服务/新研究架构；未覆盖用户未提交修改；未全仓 fmt；未删历史原始记录。
