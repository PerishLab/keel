# Keel

开工前及交付、关闭 Issue 前须先阅读权威的 [PerishLab delivery governance](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md)。该文档管辖组织级的 Issue、PR、验收与交付策略；本宪章仅保留 Keel 仓库特有的架构边界、技术不变量与验证要求，不重复抄录组织政策。

## Question

Keel 是声明式数据模型描述引擎：业务调用方只声明资源、字段、关系与运行时值，引擎统一拥有控制字段、生命周期、权限、事务、存储投影、事件、缓存、estate 演进与创世（genesis）。HTTP 与底层存储皆为该闭包的投影，而非业务编写面。

## Responsibility

- **引擎核心与宏（`crates/keel`、`crates/macro`）**：负责模型编译、运行时引擎、`Wire` 存储适配器、HTTP 投影与资源声明宏。`Core` 为持有面（possession face），`Face` 为操作者作用域面（operator-scoped face）；所有资源副作用须经二者之一返回，调用方包不得持有隐藏引擎特权。
- **两个独立可执行程序（`crates/api`、`crates/cli`，对应 `PerishLab/.github#127`）**：
  - `keel-api`：服务单个已封存（sealed）estate，仅从 estate 读取模型、永不编译业务类型。接受 `--store`（`sqlite:PATH`、`postgres://` URL 或 keyword conninfo）、`--listen`（默认 `0.0.0.0:8080`）、`--prefix`（或 `KEEL_STORE`、`KEEL_LISTEN`、`KEEL_PREFIX`），以及 `--collection-retain`、`--collection-batch`、`--collection-period`（或 `KEEL_COLLECTION_RETAIN`、`KEEL_COLLECTION_BATCH`、`KEEL_COLLECTION_PERIOD`）。收到 SIGTERM 或 SIGINT 时停止接收新连接、排空在途请求并以退出码 0 退出。
  - `keel` CLI：`keel bootstrap` 依据 manifest 文件封存空置（vacant）estate，并仅将 sudo 令牌写入新建的 0600 权限 custody 文件（同模型重试报告已封存且不写 custody；明确失败时删除新建文件，提交期间存储不可用则保留）；`keel status` 报告 `vacant`、`sealed` 或 `unknown`；`keel model` 打印文件或已封存 estate 的规范 manifest。
- **调用方空间配套包**：仅组合 `keel` 公开面，无特权后门——`crates/gate`（默认凭据包）、`crates/relay`（默认 webhook 消费者）、`crates/blob`（能力门控对象元数据与预签名字节包，字节不进入 Keel）、`crates/column`（追加式不可变 Parquet 记录包，记录不进入 Keel）、`crates/document`（结构化文档模型、条件执行与原生 redb 载荷，Keel 仅持资源控制元数据）。

## Invariants

### 引擎核心、创世与演进

- 依赖方向以 `keel` 为中心；存储一律居于 `Wire` 之后，驱动行类型、SQL 方言与后端身份不得泄漏到模型或生命周期语义。
- 保留六大引擎动词（six engine verbs）；新仪式组合动词而不创建私有写路径。Rust 调用方在 `Core`、`Face` 或 `Tx` 上使用 `grant(Grant::new(who, verb, unit, scope))` 授权、`revoke(id)` 撤权；按名称派发的 Rust 行写入 `@grant` 返回 `Error::Grant`，授权读取与现有 HTTP 资源/批处理投影保持契约。
- 普通 `bind` 永不初始化空命名空间。`bootstrap` 暴露状态、持有凭证铸造与事务性封存，custody 由调用方自行持有：`Bootstrap::custody` 串行化 bootstrap 尝试，在暂存创世之后、提交之前调用一次调用方 sink；首次封存返回新 `Core`，已封存且模型完全一致返回 `None`（不铸造、不调 sink），部分 estate 或不同模型拒绝；sink 失败则回滚创世，外部副作用归 sink 自行承担（可在中断或提交失败后留存）。`adopt` 是面向未封存命名空间的显式精确投影例外。
- `bind.rename(from, to)` 仅显式迁移单个精确限定键之间的纯叶子资源重命名：字段、模式、出向点关系、root 与其余所有资源须完全一致；含 serial 字段、多对多或入向关系（含自引用）、目标已被占用、重复声明或目标存在历史身份时钟均拒绝。原生代际事务保留已存行、控制字段、出向引用与身份高水位；权限校验可拒绝且永不重写权限，失败时代际与时钟一并回滚。默认 bind 演进不变；已与目标完全一致的模型（含以该目标新 bootstrap 的 estate）视声明为 no-op，源名不再作为活跃资源或路由别名。
- 索引属于存储投影：每个 ref 列及每张 join 表的双侧均携带 `(column, expiry)` 索引。模型未变的 estate 在服务前于单事务内原地补建投影新增索引并记录新 held shape，建索引失败保持原状并拒绝 bind；缺表或存在投影未声明索引均视为 drift。列顺序遵循建库模型字段序（digest 不固定列序），由 digest 与 held shape 守卫而非与投影逐列比对。
- 遇未知 schema 变更、物理 drift、未解析查询状态、歧义身份、bootstrap custody 丢失或陈旧流游标，一律 fail-closed。

### 权限、接口投影与错误语义

- 资源路径仅输出模型声明内容：行仅含 `id`、字段与 refs，tie 仅含 `id`、`left`、`right` 与字段；expiry 与时间戳留在 Keel 内部。`@seal` 与 `@pulse` 在所有资源路径、`/batch` 与 `/query` 中均被拒绝；`@grant` 按设计在其中管理。
- `/-/keel` 为仅向 sudo 开放的运维面，以 Keel 自身语义提供行的 `created_at`、`updated_at`、`expires_at` 及游标之后的 pulse，仅用于运维、调试与黑盒证明；模型不得将 unit 命名为 `-`。
- 适配器按种类上报存储故障：`Store::Down`（无法响应，HTTP 503）、`Store::Taken`（存储拒绝唯一键，HTTP 409，返回与 Keel 自检一致的 `field <name> taken`）、`Store::Fault`（其余故障，HTTP 500）；`/health` 在单次存储往返失败时失败。调用方永不可见驱动原文或物理名，驱动原文仅入服务端日志。
- 任何声明查询面的包均须提供规范描述：有界文本、`describe`/`parse` 往返一致，并显式拒绝未知版本、字段与构造；须遵循引擎信封——先经调用方 `Face` 鉴权候选再读载荷、有界成本超限拒绝而非截断、稳定错误类、明确排序与快照范围。描述是数据而非语法。

### 缓存、唯一键、锁、生命周期与回收

- `Core` 仅在 `Wire` epoch 自缓存读以来未变时提供缓存读（SQLite 为 `data_version`，Postgres 为当前快照），跨连接与跨进程提交自动失效；无 epoch 的 `Wire` 不缓存。
- 唯一字段仅覆盖无 expiry 的活跃行，租约行（leased row）不占键；部分唯一索引、字段与 one2one ref 写检查及 estate guard 共享同一活跃度语义，单进程与多进程一致。唯一键不得含 null 分量：unique scope 须为必填字段或 ref，模型检查在读存储前拒绝可选字段。
- 读取他行的生命周期检查在存储支持时加锁：`end` 按层对级联目标加 `FOR UPDATE` 再收集下一层，`put`、`set`、`tie` 对目标加 `FOR SHARE`；Postgres `READ COMMITTED` 下并发写者等待并重读已提交行，杜绝跨进程活行/tie 指向已结束行（SQLite 单写者天然串行）。
- 查询仅在目标存活时读取 tie：`link`、`has`、`some` 共用同一 tie 读取器，指向已结束行的 tie 在所有路径不可见，读 tie 出错直接使查询失败而非空匹配。
- 行退出时释放其持有的 tie，tie 仅在持有者存活时固定目标。`end` 与 `lease` 先标记行及其 root 子树退出，再拒绝外部活行或活持有者 tie 的残余引用，确保同级联内部互引不阻塞退出；级联按层、按 unit/bond 以集合方式收集、加锁、标记与检查，语句数仅受模型规模而非行数约束。
- 每个 `Core` 后台分批回收过期业务行、grant 与 tie：`Estate.collection` 默认保留 30 天、每事务 256 行、扫描周期 60 秒；调用方可在 bind/bootstrap 前配置 `retain`（含 `forever`）、`batch`（1..=4096）与 `period`（正整数秒）。租约仅在 `expiry + retain` 后可回收；存活或保留期内的点引用者保护目标，残留 tie 保护两端，自身或任一端超保留期的 tie 优先回收；超保留期的旧过期引用者（含引用环）不永久钉住目标。每批锁定候选、锁后复检引用、校验活跃模型并独立提交；模型过时的 `Core` 拒绝回收，丢弃 `Core` 取消任务；代际清理、身份时钟与 pulse 历史保持原契约。
- `Hook::collect` 在事务外经有界尽力通道观察已提交移除身份；hook 缺失、失败、超时、panic 或通道满均不阻断、不回滚回收且不阻塞后续批次，通知可丢弃且无持久投递或重试承诺；代际 `Hook::purge` 保持原契约。行回收仅释放可复用空间，不承诺缩容或 vacuum。

### keel-blob

- `blob!` 在既有 `Asset` 旁添加遮蔽目录资源；`Vault::open` 为 async 且须通过签名 `HeadBucket`，将桶地址绑定到存于 Keel 的随机 estate 命名空间；桶凭据须具备 list/get/put/delete 权限。每次下发上传拥有独立随机名与不可变目录绑定；恢复保留快照内绑定，重置创建新命名空间。
- `POST /asset` 接受非负字节大小与小写十六进制 SHA-256，经操作者 `Face` 创建 `Asset` 并返回 `id`、`put` 及签名上传所需 `headers`；S3 端点校验签名 `Content-Length` 与 SHA-256，客户端须按声明长度和校验头上传。读取需 `Face` 可见且目录绑定中的大小与摘要未变；目录写失败可能留下无上传/下载能力的 `Asset`，无绑定的旧 `Asset` 读取返回 404。
- `Vault` 按有界分页周期列举桶前缀，仅当本 estate 存在精确绑定且对应 `Asset` 已失活（含 root 级联或租约过期）时才删除对象；目录保留身份以便重启后重访失败/滞后上传与删除。开启版本控制的桶需配置非当前版本生命周期策略以回收物理字节；恢复快照共享所恢复对象，须保持单一权威 estate，快照外对象与绑定归运维方管理。

### keel-column

- 仅组合 Keel 公开面，不改 `Wire`、`Grain`、动词或 estate 演进，不解释调用方记录语义。执行层仅用 `arrow` 与 `parquet`（承担其约每月一次的主版本升级）。
- 嵌入方可接入冻结的 `keel_column::Channel` 资源，按 source 与模式（`append`/`scan`）预置行并授予原生 `see`（预置与授权为受信任操作，私有持有 `Store` 保持封装）。`Store::of(operator, source)` 每次操作均经 `Face` 解析活跃 `Channel` 行（重试亦重新鉴权）；`source` 为表声明的 grain key，无键表拒绝作用域访问。作用域视图暴露 append、raw scan、query 与 join，写前校验整批记录、扫描与 join 执行前与 source 轴求交并拒绝指名他源的过滤/条件，拒权由 `Error::refused()` 识别。作用域 append 按操作者、token、顺序与记录派生批 token 复用分片重放窗（同标签不同内容视为不同批次；存储失败后可能部分分片已提交，须以原批重试），旧持有方调用保持原 token 与存储语义。
- 表声明时间列（非空 `UInt64`）、有序键列（`Utf8`）、`raw`（`Binary` 原样字节）、键排序与分片粒度（可选 key + 时间宽度），并可通过 `Table::field` 追加可空字段（`Bool`/`Int`/`Uint`/`Text`/`Bytes` 对应 `Boolean`/`Int64`/`UInt64`/`Utf8`/`Binary`）；全表列名唯一，附加字段不可作排序键或分片键，`Table::schema` 与 `fields` 暴露其元信息。表 `describe`/`parse` 往返规范描述（≤1 MiB，格式 1 为无附加字段，格式 2 为可空字段，省略后缀即 null 无回填，拒绝未知版本/类型/字段）。
- 列根在排他写锁下以落盘原子发布将物理声明绑定于 `model.json`（早于恢复或写入）：`Store::open` 要求精确匹配（含键序、字段、排序与粒度），不自动升级，违规在截断段或删孤儿 part 前拒绝。`Store::evolve` 显式允许追加可空字段后缀（既有布局与字段须完全一致，同模型为幂等重开，旧写者须先关闭，非热演进）：持写锁校验历史后原子替换并 sync 绑定，不重写 part/段；发布失败可能留旧或新完整绑定须重读，撕裂历史尾须先由原模型恢复。历史非空无绑定根须用 `Store::adopt` 显式声明原表：先校验引用 part schema/序/分片及完整已确认打开段（拒绝未知段名或多未发布非空段，不猜撕裂旧段，拒绝不改记录文件）再发布绑定并恢复；绑定仅描述物理存储，活 `Part` 权威仍在 Keel，跨此边界回滚旧写者须经运维兼容性评审。
- `Record` 与旧写路径保持原状并对附加字段填 null；`Record::values` 构造带位置可空前缀的 `Row` 供 `Store::write` / `Table::rows` 使用，类型或宽度不匹配在写前拒绝，类型化 WAL 项与旧项并存且共享 CRC 帧与 token/fsync 恢复。
- 追加携带批 token，仅在分片打开段 fsync 后确认（CRC 帧以 token 帧封尾，恢复时截断撕裂/未封尾段）；已在打开段或近期 part 应用的 token 直接幂等确认。段在 16 MiB（raw + 编码标量）或 5 分钟时封存为不可变 Parquet part（按排序键再按时间排序，zstd、时间 delta 编码、键字典编码与 bloom filter、页统计，禁止覆盖已有路径），并经 Keel 活跃 `Part` 行发布可见（调用方将 `stock` 接入 Graph）。保留期在单事务结束分片行并丢弃打开段，part 文件经宽限期后删除以保护在途扫描；恢复删除无活行引用的文件与已发布段。单进程持根锁，扫描持锁快照活 part 与打开段后在锁外读文件。
- 扫描 `Query` 与 `join::Query` 的 `describe`/`parse` 均遵循格式 1、≤1 MiB，拒绝未知版本/种类/字段/条件/值标签及重复声明。`Table::query`/`Store::query` 在读存储前校验（含空库）：非空半开 `[from, to)` 窗口、声明精确键谓词、去重投影列、批大小 1..=65536；`select` 按请求列序返回 Arrow batch，`count` 仅在 `Stats` 返回精确计数，不选 `raw` 不解码，历史前缀 part 缺失可空后缀返回类型化 null 数组，错误列定义拒绝。默认限额：候选 1000 万行、匹配 100 万行、文件读与打开段快照载荷各 256 MiB、批 1024 行；超限或回调错误使查询失败（无静默截断，已发批仅部分结果），`Stats` 区分打开文件、准入行组、候选/匹配/返回行与批、读者字节（含元数据与 bloom 重复读，非物理 I/O）及拷贝载荷字节（非 RSS 保证）。排序仅限单 part 与已排打开记录，无全局序、分页或持久 pin。
- `Store::join` 接受同库两逻辑输入、现有时间/键过滤、类型化 `Equal`/`Missing` 条件及单标量连接键（键类型须精确一致，等值判 null 拒绝而须用 `Missing`，null 键永不匹配，false/0/空串/空字节为普通键），执行前完整校验。默认 Left 模式（右输出列全可空），Inner 显式指定；保留全部重复组合，`join::Batch` 以非空 `present` 位图区分未匹配与全 null 匹配，输出遵循扫描与桶插入序（无全局序）。两输入在单状态锁下快照后于锁外共享扫描预算执行（右建索引左探测，仅读所需列，无持久 pin/跨库快照/RDS 事务，缺文件或读故障失败）。默认限额：右索引 10 万行 / 64 MiB、1000 万 work 步、结果 100 万行 / 64 MiB、单批 8 MiB（批行数 1..=65536，批计费 ≤64 MiB，零预算合法且正消耗即拒，全量显式拒绝不截断；单对须装入单批；计费含单元格与可见/键载荷，不含哈希表/分配器/Arrow 缓冲，非 RSS 保证，借用键探测免拷贝，work 非 CPU 时间）。`join::Stats` 分离扫描与连接计数（未匹配左行含 null 键在两模式均计数，右 null 键计数不入索引），不赋予匹配业务身份或生命周期语义。

### keel-document

- 调用方将 `stock` 接入 Graph 并声明有序集合与结构形状；Radicula 拥有 JSON 值、精确路径、存在性与原子 set/remove 批；必填字段与可空值相互独立，对象拒绝未知字段，map 接受单一形状的任意键。
- `Store::create` 将空置载荷目录绑定至单一活跃原生 root id、随机 nonce 与模型；`open` 要求精确绑定，`evolve` 递归允许兼容集合后缀与可选对象字段后缀（保留既有名称、顺序、类型与必填标志）。单排他根锁，sudo/operator/anonymous 视图仅组合同一 `Core` 的公开 `Face`/`Tx`，原生授权、root 继承与生命周期保持权威。
- 每文档发布单一 head；条件编辑或结束在原生事务内校验精确 token，冻结唯一前驱栅栏（predecessor fence）阻止同 head 二次发布。资源检查与试探元数据先于不可变 redb 载荷提交，原生提交发布可见性；二者为两阶段独立存储提交而非分布式事务，原生失败可能留下未引用载荷并保留类型化存储错误（不隐含领域冲突亦不授权自动重放）。
- 读取按文档解析当前 head 与不可变载荷。查询快照候选身份、经调用方 `Face` 过滤后评估类型化 `Equal`/`Missing` 条件与精确路径投影（投影别名省略缺失值、保留显式 null，遍历类型错即拒）；查询描述规范为格式 1、≤1 MiB、最多 256 条件与 256 投影，`describe`/`parse` 往返，拒绝未知/非法/重复/超额声明；执行对候选数、匹配行与拷贝载荷设限，超限显式拒绝并在 `Stats` 上报。
- 运行中存储为在途读者保留旧载荷；重开须在双声明下校验原生 root 与全部当前文档后才发布演进或清理未引用载荷，未知绑定、缺失当前载荷、原生枚举失败或触及原生查询容量上限均中止清理（不将截断列表视为完整），旧正文回收后仍保留修订栅栏。
- 公开错误位置 `parts` 为解码后路径段而非指针串，领域 patch 故障保留操作索引与 Radicula 错误码。首个载体仅认证单根写者在本地 redb + 原生 SQLite 控制元数据上的组合，不承诺多写者根或其他后端等价性。

### 源码与词汇纪律

- 源码禁止任何注释；通过清晰命名、类型、模块与测试表达语义。仓库散文仅限于获准的根目录文档；发布说明存于 Depot。
- 词汇增量随实现共存；仅在 `ectropy.toml` 注册真实复合产品词素，不维护平行源码术语表。
- 公开语义变更须在同一次变更中更新本宪章并运行 `plumb affirm --write` 重新确认。

## Non-goals

- **认证与身份策略**：认证止步于 Keel 之前；调用方证明凭据并注入单个活跃身份行 id 作为 `Operator`，Keel 永不介入登录、密码、会话、找回、OIDC 或产品身份策略。
- **库级配置与环境发现**：`keel` 库不读配置文件、不发现路径、不知晓环境变量；调用方自行构造 `Estate`、打开 `Wire`、选择监听值并传入，仅可执行程序处理命令行标志与环境变量。
- **存储重置与文本查询语言**：`Postgres` 适配器不暴露 schema 重置操作（空置测试库须在 Keel 外部准备）；任何包均不添加文本查询语言，引擎亦不解析查询文本。
- **运维面依赖与超租约占位**：产品不得依赖 `/-/keel`，业务截止期须保留为产品字段；超出租约的占位语义由产品自行建模。
- **外部计算引擎与跨库承诺**：`keel-column` 不引入 DataFusion，不提供跨库 join 或查询优化器；`keel-document` 不提供跨文档快照、历史正文读 API 或多写者根承诺。
- **手工发布与主干直提**：绝不手工发布 crate（绕过 wharf 将缺失分发记录），亦不在 `main` 分支直接提交。

## Authorities

- **工作区布局（以 `plumb.toml` 为准）**：
  - `crates/keel`：模型编译器、运行时引擎、适配器与 HTTP 投影。
  - `crates/api`：`keel-api` 二进制及与 CLI 共享的存储打开与仪式。
  - `crates/cli`：`keel` 运维 CLI。
  - `crates/macro`：资源声明宏。
  - `crates/gate`、`crates/relay`：调用方空间的默认凭据与 webhook 包。
  - `crates/blob`、`crates/column`、`crates/document`：对象目录、Parquet 列存与 redb 文档扩展包。
  - `Cargo.toml`、`Cargo.lock`：Rust 工作区锚点。
  - `Containerfile`：`keel-api` 镜像构建文件，构建上下文仅含本文件与同目录 `keel-api` 二进制，不烘焙任何配置。
  - `docker-compose.yml`：本地手动调试用 PostgreSQL，无测试依赖。
  - `.cargo`：`perish` registry 配置。
  - `.runseal`：已提交的惰性 Runseal 资源（由 `deno fmt` 与 `deno check` 守卫）。
- **发布与分发权威（`plumb.toml [release]`）**：
  - 发布权威为 `https://releases.keel.perish.uk`，无内置 skill（`skill = false`），遵循 `plumb release --help` 生命周期。
  - wharf 按依赖顺序将 `keel-macro`、`keel`、`keel-relay`、`keel-blob`、`keel-column`、`keel-document`、`keel-gate` 发布至 `perish` registry（`cargo.perish.uk`）并逐个从索引回读确认；重跑仅补发缺失项。
  - 同一 marker 携带多平台 `keel` CLI 与仅限 Linux（`install = false`）的 `keel-api`，并由根 `Containerfile` 构建推送 `ghcr.io/perishlab/keel:<version>`。
  - 稳定版本在打下一个 marker 前须在 Depot 补齐双语变更日志；无调用方迁移也须显式声明。

## Verification

- 每次提交由 `plumb configuration install` 投影的 git hook 经 `plumb guard` 证明；落盘前须通过完整本地门禁：

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo check --locked --workspace --all-features --release
plumb doctor .
ectropy .
```

- L2 进程内路由契约测试：`cargo test -p keel --test route` 与 `cargo test -p keel-gate --test forge`。
- 宪章或公开语义改动须执行 `plumb affirm --write` 更新 `.plumb/affirmed.toml`，并确认 `plumb doctor .` 无 `document.charter-skeleton`、`document.unstructured-whitelist`、`document.bailiwick-indexed`、`structure.seat-affirmed` 或 `unknown to the skeleton` 告警。

## Exit

- 严禁在 `main` 上提交；须在主题分支或 Concord Member 上开发。
- Issue 驱动的变更须在完整本地门禁全绿后经其 Concord Member 交付；`plumb land` 仅用于无 Issue 承载的工作。
- 退出前须确认：所有受影响技术约束已回写本宪章并经 `plumb affirm --write` 确认，工作区仅含预期变更且无未跟踪残留，本地提交携带有效 `Plumb-Guard-Proof` 尾注。
