# Keel

`perish/keel` 是 Simplex 的一体化深模块存储与领域模型引擎 Lemma。存储内核采用纯 `.sx` 确定性计算：定偏移块设备契约 `Place`、双 `MetaPage`、不可变写时复制 B+Tree、Redo-only WAL 与零锁 MVCC；声明式资源、投影与迁移构成领域模型面。

## 分层边界

| 层次 | 职责 | 宿主副作用边界 |
| --- | --- | --- |
| `Place` / 故障盘 | 定偏移读写、脏暂存、显式 `sync` 屏障与确定性断电/撕裂/比特翻转/I/O 拒绝注入 | 纯内存确定性计算 |
| 页封套与页池 | 自校验物理页头、显式 `Pin / Unpin` 与确定性驱逐 | 纯内存确定性计算 |
| 空间位图与世代回收 | 最低空闲物理页分配、写事务暂存与旧页延迟回收 | 纯内存确定性计算 |
| MetaPage / CoW B+Tree / WAL | 双元页、不可变路径复制、Redo 日志与检查点 | 纯内存确定性计算 |
| 宿主文件适配 | 三端定偏移文件与物理刷盘 | 唯一接触宿主 `fs` 的外层适配面 |

## 已交付契约

- **`keel.shape` / `keel.place`**：定偏移块设备契约与确定性故障注入盘，支持 `512B` / `4096B` 扇区、`4096B`（`shape.compact`）与 `16384B`（`shape.wide`）物理页、脏暂存与显式 `sync` 屏障，以及 `crash` / `tear` / `rot` / 分类 I/O 拒绝注入。
- **`keel.seal` / `keel.page`**：定长强校验物理页封套（`56B` 小端页头 + 载荷区 + `8B` 页尾印记，总开销 `64B`，有效载荷上限 `4032B` / `16320B`）。头部绑定魔数 `0x4b45454c`、版本号、页角色（`meta` / `free` / `branch` / `leaf` / `spill` / `log`）、物理页号（检出错位写 `Flaw.stray`）、世代 `epoch`、`lsn`、载荷长度与页宽，并以双路独立 CRC-64（ECMA-182 + Jones，128 位摘要）及页尾 `main ^ twin` 印记覆盖全页字节，确定性检出单比特翻转、扇区撕裂半页、非法头部与越界载荷。
- **`keel.slot` / `keel.pool`**：建立在 `&var place.Place` 之上的零 `mmap` 显式引用计数 `Pin / Unpin` 连续内存帧缓冲池。支持固定容量自动适配 `4096B` / `16384B` 页宽、驻留命中零磁盘读、确定性 Clock 二次机会驱逐、在途 `pin > 0` 帧不可驱逐与全满背压（`Status.full`）、`unpin` 下溢拒绝（`Status.under`）、脏页驱逐写回与失败回退保护，以及单页 `flush` 与全池按页号升序 `sync`（仅在 `Place.sync` 成功后清脏）。
- **`keel.space.map`** 按 `u64` 位图字扫描并分配最低空闲物理页号。保留页固定占据页号前缀，`allocated + free + reserved == capacity`。`release` 拒绝保留页、越界页和当前空闲页。容量耗尽时，调用方用 `expand` 取得保留原有分配状态的新位图，再重试 `claim`。`pack` 生成 48 字节小端头部和连续位图字，`unpack` 验证魔数、精确长度、双路 CRC-64、保留位、尾部填充位与分配计数。
- **`keel.space.epoch`** 为读快照签发单调递增令牌，`minimum` 返回最低活跃世代。单个写事务暂存新页与拟淘汰页。`abort` 归还新页，`commit` 按世代与登记顺序将旧页排入退休队列。调用方在根持久化屏障成功后用 `sync` 确认水位线。`reclaim` 要求根持久化水位线至少等于退役世代，并且没有活跃快照，或最低活跃世代严格大于退役世代。回收后，已跨过的世代禁止再登记快照。调用方通过 `open` 设定每份记录表的容量，并用 `widen` 在容量耗尽时取得保留事务、快照与退役队列的新状态。`pack` 输出位图镜像，事务暂存、快照令牌与退休队列驻留内存。
- **`keel.root.meta` / `keel.root.free`**：物理页 `0/1` 双 `MetaPage` 超级块格式与空闲位图页持久化契约。复用 `keel.page` 信封（`4096B` / `16384B` 物理页号绑定、`Role.meta` 标签、`epoch`、`lsn` 及双路 CRC-64 + 页尾印记），在 `80B` 小端载荷中绑定引擎魔数 `0x544f4f524c45454b`、版本号、扇区/页几何、单调提交世代 `epoch`、主数据树根页号（空树哨兵 `0xffffffffffffffff`）、空闲位图起止页范围、总页容量与检查点 `lsn`，并校验奇偶槽绑定、容量边界及根页号不得指向 `0/1` 或与位图页重叠；`keel.root.free` 负责 `space.map` 跨 `Role.free` 页的编解码、写入、持久化基线校验（`solid`）与启动审计（`audit`）。
- **`keel.root.mount` / `keel.root.swap`**：确定性双槽择优恢复协议与双屏障原子切根状态机。`swap.format` 扫描全盘确认所有物理页均为空白，拒绝覆盖任何非空或损坏盘，按先写初始位图并执行第一次 `sync` 与基线校验、再写槽 `0` 超级块并执行第二次 `sync` 与回读校验的顺序完成创世初始化；`swap.Gate` 强制顺序执行 `stage -> fence/flush -> commit/seal`，第一屏障拒绝任何脏超级块槽并核验新数据根与位图页均已洁净落盘，未通过前严禁触碰目标超级块槽；第二屏障严格按 `epoch % 2` 交替写入对侧槽位，失败或撕裂时清除未提交草稿且不推进已确认世代与 `space.epoch` 持久化水位线；`mount.recover` 独立扫描并审计槽 `0/1` 及其引用的位图与数据根页，双槽合法择高世代，坏槽自动剔除并返回诊断回执，双槽全毁、错位写、页规格/魔数/版本不匹配或读拒绝时严格失败关闭。
- **`keel.tree`（`order` / `frame` / `leaf` / `branch` / `chain` / `split` / `graft` / `merge` / `climb` / `wood`）**：建立在 `keel.pool`、`keel.space.epoch` 与 `keel.root` 之上的纯不可变路径拷贝 CoW B+Tree 引擎。支持字典序无符号字节键比较与 `4096B` / `16384B` 物理页双规格键长/值长上限校验；`leaf` 与 `branch` 均采用有序二分槽目录加页内首尾最长公共前缀压缩编码，并在每次加载路径节点时严格校验偏移、单调性与合法子页号；超过内联阈值的大值由 `chain` 自动切分为不可变 `Role.spill` 溢出页链（每页经 K2 双重 CRC-64 强校验保护，读链执行精确总字节数与有界防环检查，仅在覆盖或删除原记录时将旧链逐页登记至 K3 世代回收器，分裂/借位/合并搬迁期间共享不变溢出链且绝不误回收）；`merge` 与 `climb` 实现物理零原地覆写的自叶向根路径复制、字节均衡且抗前缀断裂的满载分裂、删除下溢邻页借位旋转与合并重平衡以及根节点增高与降高收缩（空树收敛为 `meta.none`），配合 K3 世代延迟回收与 K4 双 `MetaPage` 原子切根实现快照隔离与断电零损坏回滚。
- **`keel.root.view`（`bound` / `range` / `prefix` / `stack` / `snapshot` / `cursor`）**：建立在 K2 `Pool`、K3 `Epoch`、K4 `Gate` 与 K5 不可变 CoW B+Tree 之上的零锁 MVCC 快照读与双向范围游标层。`snapshot.Snapshot` 在开启时绑定确切已提交 `(root, epoch)` 并在 K3 活跃世代注册表登记单调票据钉住 `Min-Active-Generation <= snapshot.epoch`，保障并发新世代写事务与分裂合并期间旧树页及旧溢出链绝不被提前覆写；关闭支持幂等注销且不误伤同世代其他并发读者，解封后 K3 立即安全回收淘汰页。`cursor.Cursor` 与 `stack.Walk` 物理不依赖叶子兄弟指针，仅靠有界显式根到叶路径栈按需通过 `Pool` 读取并立即 `unpin`（全程零 pin 泄漏，支持 `Pool.pinned()` 审计），覆盖空树、单叶树与多层深树上的点查 `get`（含内联值与跨多页大值溢出链透明拼装）、`first` / `last` / `seek`（`>=`） / `after`（`>`） / `floor`（`<=`） / `under`（`<`）定位及双向单调 `next` / `back` 与任意位置即时反向折返。`bound.Bound`、`range.Range` 与 `prefix.from` 提供 `open` / `included` / `excluded` 全部上下界组合、空区间零 I/O 剪枝，以及空前缀全表与全 `0xFF` 前缀自动退化为无上界（`open`）的完备字节前缀范围构造。
- **`keel.root.command`（`stamp` / `entry` / `packet` / `clock` / `reply` / `apply`）**：确定性事务命令帧规范二进制线格式、定序前环境盖章契约、单调逻辑时钟护栏与纯函数式确定性状态机应用器。`stamp.Stamp` 在定序前将单调时间戳 `time: u64`、定宽 `32B` 调用主体身份摘要 `actor` 与定宽 `32B` 确定性随机种子 `seed` 固化入帧，提供零宿主熵的确定性派生（`derive` / `mix` / `stream`）；`entry.Batch` 与 `packet.Frame` 采用全小端零填充定宽 `104B` 帧头（魔数 `0x444d434c45454b31`、版本 `1`、定序槽 `lsn`、基底世代 `base`、`Stamp`、操作计数与载荷字节长）加定宽长度前缀操作列表（支持 `put`、`erase`、`absent` / `equal` 原子 `CAS` 先决条件、`derive` 种子派生与同帧读己所写 `copy`）与帧尾 `16B` `keel.seal` 双重 CRC-64，任何魔数/版本失配、截断、越界、未知操作码、无值操作带载荷、校验失配或残留尾随垃圾字节均严格失败关闭，且编解码往返 100% 逐字节恒等；`clock.Water` 强制校验 `time >= prior_time`、`lsn > prior_lsn` 与 `base == epoch`；`apply.Runner` 全程零系统时钟与宿主熵读取，先在当前世代快照视图原子核验全部 `CAS` 先决条件，任一冲突或异常均零副作用回滚（树根、水位与 K3 分配/退休计数零泄漏），通过后在单世代内顺序应用整批变更并产出新 CoW 根、页分配/退休账本与双 CRC-64 回执摘要。

外部单元测试与故障向量归档于 [Keel 规格源](https://specs.keel.perish.uk)。
