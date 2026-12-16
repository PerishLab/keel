# Keel

`perish/keel v0.35.0` 是 Simplex 的一体化深模块存储与领域模型引擎 Lemma。存储内核采用纯 `.sx` 确定性计算：定偏移块设备契约 `Place`、双 `MetaPage`、不可变写时复制 B+Tree、Redo-only WAL 与零锁 MVCC；声明式资源、投影与迁移构成领域模型面。

## 分层边界

| 层次 | 职责 | 宿主副作用边界 |
| --- | --- | --- |
| `Place` / 故障盘 | 定偏移读写、脏暂存、显式 `sync` 屏障与确定性断电/撕裂/比特翻转/I/O 拒绝注入 | 纯内存确定性计算 |
| 页封套与页池 | 自校验物理页头、显式 `Pin / Unpin` 与确定性驱逐 | 纯内存确定性计算 |
| 空间位图与世代回收 | 最低空闲物理页分配、写事务暂存与旧页延迟回收 | 纯内存确定性计算 |
| MetaPage / CoW B+Tree / WAL | 双元页、不可变路径复制、Redo 日志与检查点 | 纯内存确定性计算 |
| 宿主文件适配 | 三端定偏移文件、目录租约与物理刷盘 | `keel.space.disk` |
| Estate 与 CLI | 创世封印、主体授权、领域模型、代际迁移及本地操作投射 | `apps/keel` 读取命令、环境和磁盘 |

## 已交付契约

- **`keel.shape` / `keel.place`**：定偏移块设备契约与确定性故障注入盘，支持 `512B` / `4096B` 扇区、`4096B`（`shape.compact`）与 `16384B`（`shape.wide`）物理页、脏暂存与显式 `sync` 屏障，以及 `crash` / `tear` / `rot` / 分类 I/O 拒绝注入。
- **`keel.seal` / `keel.page`**：定长强校验物理页封套（`56B` 小端页头 + 载荷区 + `8B` 页尾印记，总开销 `64B`，有效载荷上限 `4032B` / `16320B`）。头部绑定魔数 `0x4b45454c`、版本号、页角色（`meta` / `free` / `branch` / `leaf` / `spill` / `log`）、物理页号（检出错位写 `Flaw.stray`）、世代 `epoch`、`lsn`、载荷长度与页宽，并以基于 `perish/wenzi 0.2.0` 的硬件加速校验（`wenzi.deflate.check.{crc,adler}` CLMUL IEEE CRC-32 与 AVX2 Adler-32，经双路 SplitMix64 雪崩混合产出 128 位 `main` / `twin` 摘要）及页尾 `main ^ twin` 印记覆盖全页字节，确定性检出单比特翻转、扇区撕裂半页、非法头部与越界载荷。
- **`keel.slot` / `keel.pool`**：建立在 `&var place.Place` 之上的零 `mmap` 显式引用计数 `Pin / Unpin` 连续内存帧缓冲池。支持固定容量自动适配 `4096B` / `16384B` 页宽、驻留命中零磁盘读、确定性 Clock 二次机会驱逐、在途 `pin > 0` 帧不可驱逐与全满背压（`Status.full`）、`unpin` 下溢拒绝（`Status.under`）、脏页驱逐写回与失败回退保护，以及单页 `flush` 与全池按页号升序 `sync`（仅在 `Place.sync` 成功后清脏）。
- **`keel.space.map`** 按 `u64` 位图字扫描并分配最低空闲物理页号。保留页固定占据页号前缀，`allocated + free + reserved == capacity`。`release` 拒绝保留页、越界页和当前空闲页。容量耗尽时，调用方用 `expand` 取得保留原有分配状态的新位图，再重试 `claim`。`pack` 生成 48 字节小端头部和连续位图字，`unpack` 验证魔数、精确长度、128 位硬件加速校验摘要、保留位、尾部填充位与分配计数。
- **`keel.space.epoch`** 为读快照签发单调递增令牌，`minimum` 返回最低活跃世代。单个写事务暂存新页与拟淘汰页。`abort` 归还新页，`commit` 按世代与登记顺序将旧页排入退休队列。调用方在根持久化屏障成功后用 `sync` 确认水位线。`reclaim` 要求根持久化水位线至少等于退役世代，并且没有活跃快照，或最低活跃世代严格大于退役世代。回收后，已跨过的世代禁止再登记快照。调用方通过 `open` 设定每份记录表的容量，并用 `widen` 在容量耗尽时取得保留事务、快照与退役队列的新状态。`pack` 输出位图镜像，事务暂存、快照令牌与退休队列驻留内存。
- **`keel.root.meta` / `keel.root.free`**：物理页 `0/1` 双 `MetaPage` 超级块格式与空闲位图页持久化契约。复用 `keel.page` 信封（`4096B` / `16384B` 物理页号绑定、`Role.meta` 标签、`epoch`、`lsn` 及 128 位硬件加速校验摘要 + 页尾印记），在 `80B` 小端载荷中绑定引擎魔数 `0x544f4f524c45454b`、版本号、扇区/页几何、单调提交世代 `epoch`、主数据树根页号（空树哨兵 `0xffffffffffffffff`）、空闲位图起止页范围、总页容量与检查点 `lsn`，并校验奇偶槽绑定、容量边界及根页号不得指向 `0/1` 或与位图页重叠；`keel.root.free` 负责 `space.map` 跨 `Role.free` 页的编解码、写入、持久化基线校验（`solid`）与启动审计（`audit`）。
- **`keel.root.mount` / `keel.root.swap`**：确定性双槽择优恢复协议与双屏障原子切根状态机。`swap.format` 扫描全盘确认所有物理页均为空白，拒绝覆盖任何非空或损坏盘，按先写初始位图并执行第一次 `sync` 与基线校验、再写槽 `0` 超级块并执行第二次 `sync` 与回读校验的顺序完成创世初始化；`swap.Gate` 强制顺序执行 `stage -> fence/flush -> commit/seal`，第一屏障拒绝任何脏超级块槽并核验新数据根与位图页均已洁净落盘，未通过前严禁触碰目标超级块槽；第二屏障严格按 `epoch % 2` 交替写入对侧槽位，失败或撕裂时清除未提交草稿且不推进已确认世代与 `space.epoch` 持久化水位线；`mount.recover` 独立扫描并审计槽 `0/1` 及其引用的位图与数据根页，双槽合法择高世代，坏槽自动剔除并返回诊断回执，双槽全毁、错位写、页规格/魔数/版本不匹配或读拒绝时严格失败关闭。
- **`keel.tree`（`order` / `frame` / `leaf` / `branch` / `chain` / `split` / `graft` / `merge` / `climb` / `wood`）**：建立在 `keel.pool`、`keel.space.epoch` 与 `keel.root` 之上的纯不可变路径拷贝 CoW B+Tree 引擎。支持字典序无符号字节键比较与 `4096B` / `16384B` 物理页双规格键长/值长上限校验；`leaf` 与 `branch` 均采用有序二分槽目录加页内首尾最长公共前缀压缩编码，并在每次加载路径节点时严格校验偏移、单调性与合法子页号；超过内联阈值的大值由 `chain` 自动切分为不可变 `Role.spill` 溢出页链（每页经 K2 128 位硬件加速校验强保护，读链执行精确总字节数与有界防环检查，仅在覆盖或删除原记录时将旧链逐页登记至 K3 世代回收器，分裂/借位/合并搬迁期间共享不变溢出链且绝不误回收）；`merge` 与 `climb` 实现物理零原地覆写的自叶向根路径复制、字节均衡且抗前缀断裂的满载分裂、删除下溢邻页借位旋转与合并重平衡以及根节点增高与降高收缩（空树收敛为 `meta.none`），配合 K3 世代延迟回收与 K4 双 `MetaPage` 原子切根实现快照隔离与断电零损坏回滚。
- **`keel.root.view`（`bound` / `range` / `prefix` / `stack` / `snapshot` / `cursor`）**：建立在 K2 `Pool`、K3 `Epoch`、K4 `Gate` 与 K5 不可变 CoW B+Tree 之上的零锁 MVCC 快照读与双向范围游标层。`snapshot.Snapshot` 在开启时绑定确切已提交 `(root, epoch)` 并在 K3 活跃世代注册表登记单调票据钉住 `Min-Active-Generation <= snapshot.epoch`，保障并发新世代写事务与分裂合并期间旧树页及旧溢出链绝不被提前覆写；关闭支持幂等注销且不误伤同世代其他并发读者，解封后 K3 立即安全回收淘汰页。`cursor.Cursor` 与 `stack.Walk` 物理不依赖叶子兄弟指针，仅靠有界显式根到叶路径栈按需通过 `Pool` 读取并立即 `unpin`（全程零 pin 泄漏，支持 `Pool.pinned()` 审计），覆盖空树、单叶树与多层深树上的点查 `get`（含内联值与跨多页大值溢出链透明拼装）、`first` / `last` / `seek`（`>=`） / `after`（`>`） / `floor`（`<=`） / `under`（`<`）定位及双向单调 `next` / `back` 与任意位置即时反向折返。`bound.Bound`、`range.Range` 与 `prefix.from` 提供 `open` / `included` / `excluded` 全部上下界组合、空区间零 I/O 剪枝，以及空前缀全表与全 `0xFF` 前缀自动退化为无上界（`open`）的完备字节前缀范围构造。
- **`keel.root.command`（`stamp` / `entry` / `packet` / `clock` / `reply` / `apply`）**：确定性事务命令帧规范二进制线格式、定序前环境盖章契约、单调逻辑时钟护栏与纯函数式确定性状态机应用器。`stamp.Stamp` 在定序前将单调时间戳 `time: u64`、定宽 `32B` 调用主体身份摘要 `actor` 与定宽 `32B` 确定性随机种子 `seed` 固化入帧，提供零宿主熵的确定性派生（`derive` / `mix` / `stream`）；`entry.Batch` 与 `packet.Frame` 采用全小端零填充定宽 `104B` 帧头（魔数 `0x444d434c45454b31`、版本 `1`、定序槽 `lsn`、基底世代 `base`、`Stamp`、操作计数与载荷字节长）加定宽长度前缀操作列表（支持 `put`、`erase`、`absent` / `equal` 原子 `CAS` 先决条件、`derive` 种子派生与同帧读己所写 `copy`）与帧尾 `16B` `keel.seal` 128 位硬件加速校验摘要，任何魔数/版本失配、截断、越界、未知操作码、无值操作带载荷、校验失配或残留尾随垃圾字节均严格失败关闭，且编解码往返 100% 逐字节恒等；`clock.Water` 强制校验 `time >= prior_time`、`lsn > prior_lsn` 与 `base == epoch`；`apply.Runner` 全程零系统时钟与宿主熵读取，先在当前世代快照视图原子核验全部 `CAS` 先决条件，任一冲突或异常均零副作用回滚（树根、水位与 K3 分配/退休计数零泄漏），通过后在单世代内顺序应用整批变更并产出新 CoW 根、页分配/退休账本与 128 位 `keel.seal` 回执摘要。
- **`keel.root.journal`（`segment` / `record` / `batch` / `writer` / `replay`）**：建立在 `keel.place`、`keel.page`、`keel.root` 与 K7 盖章命令帧之上的纯追加 Redo-only WAL、多事务批次 Group Commit 刷盘与幂等 LSN 前滚崩溃恢复层。`segment.Segment` 封装段头页（`Role.log` 页信封加 `80B` 段载荷，绑定魔数 `0x4c41574c45454b31`、版本号、扇区/页几何、起始锚点页 `anchor`、段页数、`base` 起始 `lsn`、段世代 `epoch` 与 128 位硬件加速校验摘要），格式化前扫描确认目标区全空，拒绝覆写非空盘并在 `sync` 后核验持久化基线；`record.Meta` / `record.Record` 定义 `64B` 记录头（魔数 `0x4452434c45454b31`、版本、批次标记、载荷长、连续递增 `lsn`、事务世代 `epoch`、段世代、物理起始页号 `page` 与头校验）+ 完整 K7 命令帧 + `24B` 头尾 128 位硬件加速校验摘要与围栏印记，并按 `32B` 分片头确定性切分为 `1..N` 个 `Role.log` 物理页，严格防止旧轮次残留与错位扇区误认；`batch.Batch` 与 `writer.Writer` 实现两阶段确定性 Group Commit：先在完整克隆的 `epoch.Epoch`（含实时回收队列容量与占用、活跃快照注册表及页位图）上按序试演批次内 `1..N` 帧（在写盘前即拒绝 `CAS` 冲突、非法帧或回收队列满 `Status.full` 而不消耗 `lsn`，已接纳帧分配严格连续递增 `lsn`），随后顺序写入 WAL 尾部、核验写前无静默页撕裂并执行单次 `Place.sync()` 与 `disk.base` 逐页回读校验，持久化确认后原子切换已演进的克隆 `epoch.Epoch` 并推进可见提交水位，写入/刷盘失败或撕裂时整批返回未确认错误且不向已确认树根、回收队列或 MVCC 快照暴露任何未刷盘状态；`replay.boot` / `replay.recover` / `replay.Link` 以 K4 `MetaPage` 已持久化 `checkpoint_lsn` 与检查点主树根为起点，幂等跳过 `lsn <= checkpoint_lsn` 并顺序前滚重放后续合法帧，精确区分末端全零 EOF/前缀扇区撕裂（安全回退游标至末条合法 `lsn` 后方，支持无检查点反复追加与二次撕裂崩溃的 100% 幂等恢复）与中间静默腐烂/空洞/已落盘页比特翻转（严格 Fail-Closed 拒绝）。
- **`keel.root.engine`（`bank` / `rotate` / `scan` / `order` / `fold` / `kernel`）**：统一事务引擎内核、单机零开销 `Sequencer` 定序插座、增量双屏障 `Checkpoint` 折叠状态机与多段有界 WAL 环形安全轮转层。`order.Sequencer` 定义纯 `.sx` 定序边界，在单机模式（`replicas = 1`）零网络栈依赖、零多余二次序列化拷贝直通本地 K8 Group Commit WAL，输出严格单调连续 `lsn` 回执，并在当前 WAL 段满时自动受控滚动至下一可用段槽；`bank` 与 `fold.Fold` 采用配对双槽位乒乓位图区（`Bank 0/1` 与 `MetaPage` 槽 `0/1` 物理隔离）及分阶段增量折叠状态机（`begin -> barrier -> seal` 与全同步 `run`，并在同奇偶槽位跃迁时经上一已提交世代自动执行双步安全桥接，且按目标根可达页精确构建持久化位图，绝不原地覆写当前有效 `MetaPage` 或将短暂内存快照钉住页/未来世代页漏入磁盘位图）：屏障 1 刷写 CoW 数据树脏页与对侧位图页并完成 `data_place.sync()` 及 `solid` 基线校验，屏障 2 经 `swap.Gate.advance / seal` 原子切根推进 `checkpoint_lsn` 并同步 K3 世代回收水位（同时保护已钉住历史 `K6 Snapshot` 与当前提交世代可读性）；`rotate.Ring` 与 `scan.recover` 严格贯彻 WAL 轮转铁律——仅在屏障 1 与屏障 2 全部持久化确认后才允许零擦除并回收 `max_lsn <= checkpoint_lsn` 的旧段（同时始终保持至少一个 `base <= checkpoint_lsn` 的已落盘锚点段，任何 `lsn > checkpoint_lsn` 活跃记录 100% 保留），保证 WAL 物理占用严格有界；`kernel.Plan` / `kernel.Engine` 提供统一格式化、崩溃挂载恢复（先 K4 择优恢复最高合法 `MetaPage`，再经 `scan.recover` 跨段连续幂等前滚重放 `lsn > checkpoint_lsn`，精准区分轮转擦除/建段撕裂与活跃段静默腐烂或段空洞）、定量自动/显式 `Checkpoint` 触发与零锁 MVCC 快照读写闭环。
- **`keel.space.disk`（`file` / `store`）**：全仓唯一接触编译器阶段化 `import fs` 的三端宿主定偏移文件 `Place` 边缘适配器（物理隔离于纯存储内核与零权能外部规格沙箱之外，零 `mmap`、零隐式共享文件游标竞态，实测通过 `linux-x86_64`、`windows-x86_64`、`darwin-aarch64` 三端交叉构建）。`file.Device` 按显式字节偏移 `offset` 强制校验扇区对齐与容量边界，严格按 `fs.read` / `fs.write` 单次 `8192B` 上限分段循环读写完整 `4 KiB` / `16 KiB` / `64 KiB` 页块并检出短读/短写错误（`Status.short`），提供 `flush` / `sync` 物理刷盘屏障以及与内存 `place.Place` 的 `pull` / `push` / `mirror` 桥接；`store.Store` 通过 `fs.lock(..., Lease.exclusive)` 在挂载目录侧车锁文件（`estate.lock`）上实施非阻塞独占挂载保护（阻止本机多实例并发打开同一目录破坏数据，竞争返回 `Status.busy`），统一管理 `data.keel` / `log.keel` 与目录持久化屏障（兼容 Windows `Fault.alien` 目录语义）。
- **`keel.space.chaos`（`seed` / `book` / `audit` / `rot` / `fault` / `work` / `driver`）**：100% 零宿主权能纯 `.sx` 确定性伪随机混沌状态机与百万步规模审计套件。由显式种子 `SplitMix64 + Xoshiro256**`（`seed.Seed`）驱动 `kernel.Engine` 与独立内存黄金账本（`book.Book`）同步演进，覆盖单帧与多帧 Group Commit、`put` / `erase` / `absent` / `equal` CAS / `derive` / `copy`、前缀压缩键、多页 `Role.spill` 溢出链、并发 MVCC 快照钉住、增量/全量 Checkpoint 与 WAL 段轮转，并确定性注入断电丢弃未 `sync` 缓冲、WAL 写/刷盘拒绝、WAL 尾页与 `MetaPage` 半页扇区撕裂写以及活跃树页/溢出页/双元页/活跃 WAL 记录静默比特翻转；每次恢复后严格核验三项铁律——已确认事务 `0` 丢失（点查 + 正向/反向全表游标逐字节恒等）、未确认事务 `0` 泄漏、物理空闲页 `0` 失账（`banks + reachable + pending == allocated` 且洁净检查点重启后 `pending == 0` 与 `pinned == 0`）及坏块 100% 确定性失败关闭检出；提供可调步数 `driver.run` / `driver.suite` / `driver.shard` 驱动，支持常规规格快速门禁与 `1,000,000` 步规模分片长跑审计。
- **`keel.space.model`（`field` / `key` / `tuple` / `schema` / `record` / `index` / `link` / `query` / `store` / `audit`）**：建立在 K5/K6/K7/K9 事务引擎之上的纯 `.sx` 声明式类型化领域模型、无歧义保序元组键编码与单事务索引/引用完整性原子投射层（零 SQL 解析、零无 Schema 裸写）。`field` 与 `schema` 声明命名资源、8 类强类型字段（`Bool` / `U64` / `I64` / `Timestamp` / `Enum` / 定长 `Id` / 经 RFC 3629 UTF-8 校验的变长 `Text` / 变长 `Bytes`，均支持必填与 `Optional` 空值语义）、单列与复合主键、单列与多列复合唯一约束（`Unique Index`）、有序多列二级索引（`Secondary Index`）及跨资源与自引用有向引用关系（`Link` / `Restrict` 保护）；`tuple` 与 `key` 实现严格保序且无前缀碰撞歧义的字节键编码（无符号整数与时间戳大端编码、`I64` 经 `^ 0x8000000000000000` 符号位翻转大端编码、`Optional` 空值 `0x00` 严格先于非空 `0x01 + payload`、变长 `Text` / `Bytes` 采用 `0x00 -> 0x00 0xFF` 转义与 `0x00 0x00` 封口并支持无损反向解码），并按 `0x01` 主表行、`0x02` 唯一索引、`0x03` 二级索引与 `0x04` 反向引用边严格隔离物理键空间；`record` 提供带魔数/版本/表标签校验的紧凑行编解码与局部字段 `Patch` 合并（禁止篡改主键列）；`store` 将 `insert`、`update`、`patch` 与 `delete` 投射为底层 K9 单次原子 `CAS` 事务（校验 Schema、唯一约束与非空 `Ref` 目标存在性，更新时精确计算索引与引用差集并清理旧键，删除时实施 `Restrict` 活跃引用拦截并允许无外部引用时的自引用节点安全清理，任何冲突或违例整事务零副作用中止）；`query` 提供按主键与唯一索引精确点查、多列二级/唯一索引前缀加有序开闭上下界正反向分页扫描（带 `take` 与游标续扫锚点 `after` 并自动回表校验还原）及有向 `Ref` 正反向关联遍历；`audit.check` 执行全库主表、唯一索引、二级索引与反向引用边 100% 双向一致性及零 pin 泄漏审计。

- **`keel.space.evolve`（`codec` / `catalog` / `history` / `plan` / `map` / `rule` / `diff` / `shift` / `apply`）**：持久化规范模型 `Catalog`、只读演化差异预检与支持精确 `rename` 的单事务原子代际迁移引擎。`codec` 与 `catalog` 按资源与声明序规范序列化完整领域 Schema（资源、字段类型/可空性/宽度上限、主键、唯一/二级索引与有向 `Ref` 关系）并计算顺序无关的确定性 128 位代际指纹（`keel.seal` 硬件加速校验摘要），以带魔数、物理格式版本、模型代号 `epoch` 与双校验的 `Catalog` 记录持久化于系统目录空间（`Space.catalog = 132`），并在 `Space.history = 133` 维护连续演进审计链；打开或崩溃恢复既有已封印 Estate 时强制执行双核验——遇见未知更高物理/目录格式版本或损坏 `Catalog` 立即失败关闭（`Status.version` / `Status.corrupt`），目标 Schema 指纹与当前生效 `Catalog` 不一致时拒绝直接盲写。`plan`、`rule` 与 `diff` 实现零写入只读演化预检器，精确判定 `NoOp`（`Verdict.same`）、合法前向演化 `CompatibleForward`（`Verdict.forward`：支持新增资源含索引与 `Ref`、新增 `Optional` 可选字段或带确定性默认值的必填字段、增删二级索引、新增唯一约束，以及经 `Plan.rename` / `Plan.column` 显式声明的资源与字段改名身份连续性）及不兼容拒绝 `Incompatible`（`Verdict.reject`：拦截未声明隐式删表/删列、歧义改名、主键变更、可空性/宽度/类型窄化、缺失或失配默认值及前驱代际/指纹失配）。`shift` 与 `apply` 将单步演化编排为单次 `Core` 特权 `CAS` 原子事务，同步更新 `Seal`、生效 `Catalog` 与 `History`，无损投射存量行默认值与改名列（100% 保留不可变 `entity_id`、控制头创建历史、乐观修订代数、删除墓碑及有向 `Ref` 引用连续性），全量构建新增二级/唯一索引并清理废弃索引键；若存量数据违反新增唯一约束、存在悬空引用，或在迁移刷盘任意中间步骤遭遇 `K1` 断电或扇区撕裂，恢复后原代际 `v_curr` 的 `Catalog`、索引与业务数据均 100% 无损可读。

## Estate 治理

`keel.root.gate.estate.open` 接管事务引擎和已声明的领域模型。可信鉴权适配器通过 `actor.verified` 注入已经核验的主体、Estate、作用域及资源动作授权。首次 `Estate.bootstrap` 使用具有 Core 权限的根主体，在单次 WAL 事务持久化 Estate 标识、模型指纹、根主体和逻辑时刻。重复提交相同的创世声明只读核验。根主体、Estate 或模型指纹失配时拒绝服务，恢复时按持久化记录重新校验。

`estate.project` 创建 Face。所有点查、唯一索引、范围分页、关联遍历和计数都使用凭证中固定的作用域前缀，索引唯一性和关联完整性也在该前缀内执行。每次写入校验资源及动作授权。`estate.core` 创建 Core，由创世根主体及显式 Core 权限共同授权。Core 可指定作用域执行业务操作，并按 LSN 分页读取全局审计。

变更使用类型化业务载荷。内核创建不可变 `entity_id`，绑定 `scope_id`，从命令盖章填充 `created_at`、`created_by`、`updated_at` 与 `updated_by`。系统字段名由内核保留，更新的业务主键须匹配目标主键。修订从 `1` 开始，更新和删除要求精确匹配当前修订，每次成功变更推进一代。删除保留控制头以阻止主键复用引发的旧修订重放。业务行、索引、控制头和审计写入同一原子事务。

`Estate.bootstrap` 同事务写入创世 `Seal`、首代规范 `Catalog` 与 `History(1)`；`Estate.check` / `Estate.catalog` / `Estate.review` 提供只读代际对账与演化差异预检，`Core.review` / `Core.migrate` / `Core.stage` 仅向经鉴权的 `Core` 开放只读复核、单事务原子代际迁移与历史演进审计链查询。

外部单元测试与故障向量归档于 [Keel 规格源](https://specs.keel.perish.uk)。

## 命令行

```sh
keel --help
keel --version
keel version --json
keel contract --json
keel inspect --json ./estate
keel doctor ./estate
keel evolve --check --json ./estate ./catalog.bin ./plan.tsv
keel evolve --apply --json ./estate ./catalog.bin ./plan.tsv
```

`--version` 和 `version` 读取可执行映像中的 Wharf 绑定标记，开发构建显示 `keel v0.35.0`。 `contract` 显示 16 KiB 数据页、4 KiB WAL 帧以及页封套、MetaPage、日志和 Catalog 的格式号。

命令以 `estate.lock`、`data.keel` 和 `log.keel` 打开既有 Estate。数据盘使用 16 KiB 页，WAL 使用 4 KiB 帧，扇区为 512 B，日志文件大小覆盖完整的 WAL 段环。`inspect` 和 `doctor` 可用 `KEEL_ESTATE` 指定目录。两者持共享租约，在内存中重放 WAL，显示两个 MetaPage 槽、活跃槽及检查点 LSN、创世状态和 Catalog 代际指纹。`doctor` 将可恢复的坏元页报告为健康检查失败。

演化需要由操作系统授予的 Estate 文件访问权。调用方在 `KEEL_ACTOR` 提供创世根主体的 32 字节标识，使用 64 个小写十六进制字节表示。CLI 核对持久化创世封印后以 Core 执行。用 `catalog.pack` 把目标 Schema、目标代际和当前 Catalog 指纹写成 `catalog.bin`。前向演化只接受紧接当前代际的目标。

可选的 `plan.tsv` 每行含一条规则，字段用制表符分隔。名称与 Schema 定义一致。

| 规则 | 后续字段 |
| --- | --- |
| `rename` | 原资源名、目标资源名 |
| `column` | 目标资源名、原字段名、目标字段名 |
| `fill` | 目标资源名、目标字段名、`tuple.encode` 所生成的单列默认值的小写十六进制 |

`--check` 在共享租约下返回 Schema 差异。`--apply` 持排他租约，将同一 WAL 段内生成的单笔迁移记录按扇区递增写入并显式同步。迁移所需空间超过当前空白 WAL 尾部时，命令返回失败，磁盘上的代际保持原值。退出码 `0` 表示完成，`1` 表示操作失败，`2` 表示参数或目标 Catalog 无效。使用 `--json` 时，参数与输入错误包含数字 `code`。

## 在 Simplex Lemma 中接入

下面的消费方用已安装的 stable `keel` CLI 对应的公开 Lemma 发行包生成合成空库。准备 `simplex`、`keel` 和 `curl`，在 POSIX shell 中整段运行。命令新建临时目录，所有输出都写在该目录内。

```text
workspace/
├── simplex.toml
├── lemmas/ledger/
│   ├── simplex.toml
│   └── fixture.sx
└── apps/sample/main.sx
```

依赖声明放在本地 `ledger` Lemma 的清单里。应用入口导入 `ledger.fixture`，由这个模块调用 `keel`。发行包和 seal 放入独立的 Simplex store，编译从 `workspace` 根目录执行。

```sh
(
set -eu
root=$(mktemp -d "${TMPDIR:-/tmp}/keel-sample.XXXXXX")
printf 'Sample directory: %s\n' "$root"
export SIMPLEX_HOME="$root/simplex"
release=$(keel --version)
version=${release#keel v}
store="$SIMPLEX_HOME/store/perish/keel/$version/stable"
source="https://simplex.perish.uk/perish/keel/$version/stable"
mkdir -p "$store" "$root/workspace/lemmas/ledger" "$root/workspace/apps/sample" "$root/estate"
curl -fsSL "$source/source.tar" -o "$store/source.tar"
curl -fsSL "$source/seal.toml" -o "$store/seal.toml"

cd "$root/workspace"
cat >simplex.toml <<'TOML'
schema = "simplex.workspace/v1"
lemmas = ["ledger"]
apps = ["sample"]
terms = ["journal"]
TOML

cat >lemmas/ledger/simplex.toml <<TOML
schema = "simplex.lemma/v1"

[lemma]
scope = "example"
name = "ledger"
version = "0.1.0"
channel = "stable"

[dependencies]
keel = { scope = "perish", name = "keel", version = "$version", channel = "stable" }
TOML

cat >lemmas/ledger/fixture.sx <<'SX'
import keel.{place, shape}
import keel.root.engine.kernel
import keel.root.journal.segment
import keel.space.disk.file

fn persist(name: Text, image: &place.Place) -> bool {
    let path: [u8; 32] = [0; 32]
    const size = name.write(&var path, 0)
    switch file.create(&path[..size], image.form) {
        Result.err(error) => false
        Result.ok(device) => {
            const status = device.mirror(image)
            const closed = device.close()
            status == file.Status.none && closed == file.Status.none
        }
    }
}

pub fn generate() -> Option<i64> {
    const plan = kernel.Plan { cache: 24, room: 192, slots: 4, stride: 24, auto: 0, quota: 0 }
    const data = shape.Shape { sector: shape.grain, page: shape.wide, span: shape.wide * 96 }
    const log = shape.Shape { sector: shape.grain, page: shape.compact, span: shape.compact * 96 }
    let disk = place.open(data)?
    let journal = place.open(log)?
    early plan.format(&var disk, &var journal) != segment.Status.none.raw() => Option.none
    early !persist("data.keel", &disk) => Option.some(2)
    early !persist("log.keel", &journal) => Option.some(3)
    Option.some(0)
}
SX

cat >apps/sample/main.sx <<'SX'
import ledger.fixture

pub fn main() -> i64 {
    switch fixture.generate() {
        Option.none => 1
        Option.some(status) => status
    }
}
SX

simplex build apps/sample/main.sx --home "$SIMPLEX_HOME" -o "$root/sample"
cd "$root/estate"
touch estate.lock
"$root/sample"
keel inspect --json "$root/estate"
keel doctor "$root/estate"
)
```

`Plan.format` 在两个内存 `Place` 上建立空数据盘和 WAL。示例使用 16 KiB 数据页、4 KiB WAL 帧及四段各 24 帧的 WAL 环。`file.create` 按各自的介质几何创建宿主文件，`Device.mirror` 将内存中已持久化的基线写入文件并显式同步。`estate.lock` 供 CLI 获取共享租约。

用 Simplex `v0.9.2`、Keel CLI `v0.35.0` 和 `perish/keel 0.35.0 stable`（依赖 `perish/wenzi 0.2.0 stable`）验证。`inspect` 与 `doctor` 均应退出 `0`，报告活跃槽为 `0`、检查点和重放 LSN 均为 `0`、创世状态为 `13`（未封印）、Catalog 状态为 `1`（空）。格式化后的空库已有可恢复的 MetaPage 和 WAL，完成 Estate 创世还需 `Estate.bootstrap` 持久化 `Seal`、首代 `Catalog` 和 `History(1)`。验证后只需删除命令开头打印的临时目录，其中包含合成库、应用二进制、工作区及下载缓存。

从 `keel.place` 建立定偏移介质，从 `keel.root.engine.kernel` 打开事务引擎，再用 `keel.space.model.schema` 声明资源和关系。通过 `keel.root.gate.estate` 执行创世封印、授权读写和代际演化。外部规格用 Concord 的 Anchor、Member、Claim 和 Plan 账本验证唯一性、引用保护、修订冲突、作用域隔离和恢复。Claim 的租约索引以仓库和文件路径为键，同一仓库中争用租约的 Member 使用同一作用域。
