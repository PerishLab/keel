# Keel

开工与交付或关闭 Issue 前须阅读 [PerishLab 交付治理](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md)。该文件拥有组织级 Issue、pull request、验收、版本与发布政策；本文件仅保留本封域章程与硬约束，不复写组织法源。

## Question

纯 `.sx` 生态在严禁宿主 `fs` / `net` / `clock` / `entropy` 渗入存储内核、严禁隐式文件游标与 `mmap` 透明刷脏、并要求断电撕裂与静默腐败可确定性复现的前提下，如何交付一体化深模块存储与声明式领域模型引擎？此前，本仓依赖外部 PostgreSQL 与多 crate Rust 堆叠，缺乏可对拍物理故障向量的纯内存块设备地基。

## Responsibility

Keel（正式封域 / Standing Bailiwick，`Project #20 · Simplex · 一体化深模块存储与领域模型引擎`）拥有面向纯 `.sx` 的存储内核与领域模型 Lemma `perish/keel`。根 `simplex.toml`（`simplex.workspace/v1`）声明 `lemmas/keel` 成员；外部单元测试规格归档于 `https://specs.keel.perish.uk`，公开源码包与机械印章经 Wharf 受控发布至 `https://simplex.perish.uk/perish/keel/<x.y.z>/<channel>/{source.tar, seal.toml}`，发行元数据归档于 `https://releases.keel.perish.uk`。

- **Place**：定偏移块设备契约。提供扇区/页几何、定偏移读、进入脏暂存层的定偏移写、显式持久化屏障 `sync` 与容量查询；零隐式文件游标。
- **故障注入盘**：纯内存确定性模拟盘。按虚拟步数或故障计划注入整机断电（丢弃未 `sync` 脏写）、扇区级撕裂写、静默比特翻转与分类 I/O 拒绝；失败的 `sync` 不得将脏数据标为已持久化。
- **存储内核（后续工单）**：双 `MetaPage`、不可变 CoW B+Tree、Redo-only WAL、零锁 MVCC 快照与检查点，一律建立在 `Place` 之上。
- **领域模型（后续工单）**：声明式资源、投影与迁移；调用方只声明形状，引擎拥有生命周期、权限与存储投影。

## Invariants

- **零宿主内核红线**：`lemmas/keel` 存储内核严禁导入 `fs`、`net`、`process`、`clock`、`entropy`、`env` 或 `host`。宿主定偏移文件仅允许出现在后续明确划定的最外层适配模块。
- **显式持久化与故障可复现**：写先进入脏暂存；只有 `sync` 将脏扇区原子提升为持久化基线。断电丢弃未屏障脏写；撕裂写仅落盘物理页前 `k` 个扇区；比特翻转只改持久化镜像；I/O 拒绝按类别与倒计时触发且不暗中提交。
- **纯 `.sx` 结构、词法与反魔法铁律**：全部源码遵守零注释、单字词表、`No Magic` 自证常量、`file <= 300`、`fanout <= 10`、`field <= 6`、`param <= 4`、`block <= 4`、零 `{ ... }` 骨架桩及零 SSA 克隆门禁。
- **外部规格与无锁四元组封印**：`lemmas/keel/simplex.toml` 严守 `simplex.lemma/v1` 四元组坐标契约，禁止引入 `simplex.lock` 或仓内 `tools/`；故障向量与恢复快照一致性统一由 `[release.specs]` 托管核验。

## Non-goals

- 不在本封域内核接入宿主操作系统真实文件描述符、`mmap` 或有状态隐式文件游标。
- 不保留任何旧 Rust / PostgreSQL 兼容桥接代码或多 crate 工作区。
- 不实现传输层、密码原语或通用编解码底座（分别归属 `wangluo`、`enigma`、`wenzi`）。

## Authorities

- [plumb.toml](plumb.toml) 与 `simplex.toml`：仓库骨架席位声明、封域身份（`ns = "keel"`）、Wharf 纯 Lemma 发布配置（`https://releases.keel.perish.uk`）、外部规格源（`https://specs.keel.perish.uk`）及 `simplex.workspace/v1` 成员清单。
- `lemmas/keel/simplex.toml`：`perish/keel` 四元组 Lemma 清单（`simplex.lemma/v1`）。
- 生态规划归于 [Project #20 (`Simplex · 一体化深模块存储与领域模型引擎`)](https://github.com/orgs/PerishLab/projects/20)；边界变更、存储协议扩展与验收统一记录于 `PerishLab/keel` GitHub Issues 与 pull requests。

## Verification

日常验证通过已安装的 `simplex` 驱动、`ectropy` 与 `plumb` 执行：
```sh
simplex format --check
simplex build --verify
simplex seal lemmas/keel
simplex specs <specs-dir>
ectropy .
plumb doctor .
```
提交与推送前须跑通 `simplex seal lemmas/keel`、`simplex specs <specs-dir>`、`ectropy .` 及 `plumb guard`。宪章或公开语义改动须执行 `plumb affirm --write` 更新 `.plumb/affirmed.toml`。

## Exit

- **退役（Retire）**：若更高阶形式化验证存储引擎完整覆盖本封域承诺且全生态完成无损迁移，则按治理程序冻结并退役本封域。
- **拆分（Split）**：若声明式领域模型面或特定介质适配协议形成独立演进节奏与显著体积边界，则拆分为独立下游或平行封域。
