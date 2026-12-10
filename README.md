# Keel

`perish/keel` 是 Simplex 的一体化深模块存储与领域模型引擎 Lemma。存储内核采用纯 `.sx` 确定性计算：定偏移块设备契约 `Place`、双 `MetaPage`、不可变写时复制 B+Tree、Redo-only WAL 与零锁 MVCC；声明式资源、投影与迁移构成领域模型面。

## 分层边界

| 层次 | 职责 | 宿主副作用边界 |
| --- | --- | --- |
| `Place` / 故障盘 | 定偏移读写、脏暂存、显式 `sync` 屏障与确定性断电/撕裂/比特翻转/I/O 拒绝注入 | 纯内存确定性计算 |
| 页封套与页池 | 自校验物理页头、显式 `Pin / Unpin` 与确定性驱逐 | 纯内存确定性计算 |
| MetaPage / CoW B+Tree / WAL | 双元页、不可变路径复制、Redo 日志与检查点 | 纯内存确定性计算 |
| 宿主文件适配 | 三端定偏移文件与物理刷盘 | 唯一接触宿主 `fs` 的外层适配面 |

## 已交付契约

- **`keel.shape` / `keel.place`**：定偏移块设备契约与确定性故障注入盘，支持 `512B` / `4096B` 扇区、`4096B`（`shape.compact`）与 `16384B`（`shape.wide`）物理页、脏暂存与显式 `sync` 屏障，以及 `crash` / `tear` / `rot` / 分类 I/O 拒绝注入。
- **`keel.seal` / `keel.page`**：定长强校验物理页封套（`56B` 小端页头 + 载荷区 + `8B` 页尾印记，总开销 `64B`，有效载荷上限 `4032B` / `16320B`）。头部绑定魔数 `0x4b45454c`、版本号、页角色（`meta` / `free` / `branch` / `leaf` / `spill` / `log`）、物理页号（检出错位写 `Flaw.stray`）、世代 `epoch`、`lsn`、载荷长度与页宽，并以双路独立 CRC-64（ECMA-182 + Jones，128 位摘要）及页尾 `main ^ twin` 印记覆盖全页字节，确定性检出单比特翻转、扇区撕裂半页、非法头部与越界载荷。
- **`keel.slot` / `keel.pool`**：建立在 `&var place.Place` 之上的零 `mmap` 显式引用计数 `Pin / Unpin` 连续内存帧缓冲池。支持固定容量自动适配 `4096B` / `16384B` 页宽、驻留命中零磁盘读、确定性 Clock 二次机会驱逐、在途 `pin > 0` 帧不可驱逐与全满背压（`Status.full`）、`unpin` 下溢拒绝（`Status.under`）、脏页驱逐写回与失败回退保护，以及单页 `flush` 与全池按页号升序 `sync`（仅在 `Place.sync` 成功后清脏）。

外部单元测试与故障向量归档于 [Keel 规格源](https://specs.keel.perish.uk)。
