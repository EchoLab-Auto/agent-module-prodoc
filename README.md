# agent-module-prodoc

ProDoc 文档群模块（EchoAgent 模块，**独立仓库交付**）。

从 `EchoAgentCore` 的内置模块 `source/modules/agent-module-prodoc` 迁出。文档扫描、
路径沙箱、单文件读写、文档图检查全部在本仓；Core 只保留通用接线（见「宿主侧接线」）。

## 它做什么

把一个 Markdown 目录读成 **ProDoc 文档图**所需的 `相对路径 → 全文` 映射，交给 Panel
的文档画布（`DocGraphViewer`）渲染。布局、边路由、搜索、编辑在浏览器里，**读盘在
Core**——Panel 是独立进程，没有文件系统权限模型，也不该为了看个文档去开文件接口。

模块自身的文档在 [`document/`](document/index.md)——prodoc 格式的文档群，可用面板「文档」入口
打开（或在 CLI 里 `echo-prodoc view ./document`）。

| 命令 | 语义 | 只读 |
|---|---|---|
| `RequestProDocBundle` | 扫描文档根，推回全量快照 | 是 |
| `BrowseProDocDirs` | 目录选择器逐层浏览（只列子目录） | 是 |
| `ProDocRoots` | 可打开的根列表 + 生效上限 | 是 |
| `ReadProDocFile` | 读单文件原文（冲突对照 / 合并基准） | 是 |
| `SaveProDocFile` | 保存单文件（带 `base` 冲突检测，原子写） | 否 |
| `DeleteProDocFile` | 删除单文件（`base` 不匹配则取消） | 否 |
| `ProDocCheck` | 文档图检查（断链 / 自连 / 重复 id / 环 / 孤立…） | 是 |
| `ProDocDocs` | 文档清单 / 定位链接（`op=list` / `op=link`） | 是 |

**内容不走命令回执**：宿主的命令分发只认 `Err`（转错误事件），`Ok(value)` 的返回值
被丢弃。所以快照、写回执、检查报告全部走模块事件：

| 事件 | 载荷 |
|---|---|
| `prodoc.bundle` | 文档群快照 |
| `prodoc.error` | 失败（面板显示为错误条） |
| `prodoc.roots` | 可打开的根 + 上限 |
| `prodoc.dirs` | 目录选择器的一层 |
| `prodoc.file` / `prodoc.saved` / `prodoc.deleted` | 写操作回执（带 `request_id`） |
| `prodoc.report` | 检查报告 |

## 扫描上限（与 ProDoc CLI 唯一的刻意差异）

| 项 | CLI | 本模块 |
|---|---|---|
| 单文件 | 无上限 | 1 MB |
| 篇数 | 无上限 | 2000 |
| 总量 | 无上限 | 32 MB |

CLI 是一次性页面加载，超量顶多慢；本模块走 WS 推送，一个几千文件的目录能瞬间生成
几十 MB 的事件消息，把面板的模块事件环形缓冲（200 条）撑爆。超限**明确报出被跳过
的文件**，绝不静默截断——截断的文档图会缺节点，而作者看不出是"被截了"还是"本来就
没写"。

`ProDocCheck` 遇到读取失败或超限时，仍检查已读文档，但会把 `incomplete-scan`
放在报告首位并返回 `ok: false`。优先处理提示中的文件或上限，再复查断链和孤立文档。
若没有读到任何文档但有跳过记录，直接返回跳过原因；真正的空目录仍报没有 Markdown 文件。

## 写盘与冲突合并

与 ProDoc CLI 的 `write-api.ts` **逐条对齐**：

- `base` 缺省 = 无条件覆盖（新建文件走这条）；带 `base` 时整篇**内容全等**比对，
  不引入版本号 / mtime / hash；
- 提交内容与磁盘已一致 → 幂等成功（一次网络重试不该变成"冲突"）；
- 磁盘变了 → 冲突，**不写盘**，回执带 `disk`（磁盘当前内容）；
- 带 `base` 但文件已被删 → 冲突且**不重建**（重建等于撤销别人的删除）；
- 删除同理：`base` 不匹配即取消；删除**不做合并**。

写盘用同目录临时文件 + `rename`。直接 `write` 在中断时会把参数区截断，而下次扫描会
把它当成"没有参数区"的文件、节点 id 从文件名推断，图上的连线就全断了——这是 `.md`
特有的风险。

**三路合并不在本仓**：CLI 用的是 `prodoc-core/merge.ts` 的 265 行 hunk 级 diff3，
在 Rust 里复刻必然与它语义分叉（结果是"面板说合并成功、命令行说冲突"）。所以后端只
做"逐字比对 + 原子写"，冲突时把磁盘内容回给前端，由前端跑**同一份** `merge3` 后以
`base = disk` 重发。

## 文档图检查

在 Rust 里重实现了一遍 CLI 的**图结构**检查（agent 不能在 Core 进程内起 Node 进程
去跑 CLI），覆盖断链 / 自连 / 重复 id / 环（Tarjan SCC）/ 孤立 / 空正文 / 超长 /
缺参数区 / 单轴坐标，外加一条**本模块独有**的规则：

| 规则 | 判据 | 为什么需要 |
|---|---|---|
| `multi-parent` | 同一文档被 ≥2 篇 `link` 指向 | 框只有一个位置，布局只能折中，每个父都会偏离子群中部 |

复刻就有分叉风险，所以：

1. **边界刻意划死**：只做结构与连通性检查，不做"画得好看不好看"的判断。
2. **对照过真 CLI**：`tests/cli_parity.rs` 是手动跑的对照入口（`#[ignore]` +
   `PRODOC_FIXTURE`），文件头记录实测结果，并注明上面那条是**额外**规则、对照时
   预期本模块多报。

已知有意的差异：`broken-link` 的 `file` 字段填**声明方**（CLI 留空，它拿目标名反查
不到）——排查时更想知道"谁写错了"。

## 根列表的显示名

配置里两个根可能同名——本机就真实存在：DocRenderer 的 `document/` 与 Core 仓自己的
`document/`。只显示末段的话面板里是两个一模一样的按钮。

所以 `RootEntry.label` 取**能区分的最短后缀**：从末段开始，只要有重名就把所有候选
一起往上加一层，直到全不相同。例如：

    /home/me/code/echo-tech/DocRenderer/document  →  DocRenderer/document
    /home/me/.local/share/…/source/document       →  source/document

「一起加」而不是「只把撞的那个加长」：后者会让两个按钮的长度差一倍，扫读时更乱。

`RootEntry.hint` 是 `~` 缩写的完整路径，用于第二行确认。UI 侧是两行按钮 + 顶栏
label 主、hint 次。

## Panel UI 扩展

`panel-ui/`：入口「文档」+ 一个 overlay。渲染器 vendored 在
`panel-ui/vendor/prodoc-renderer/`，diff3 在 `panel-ui/vendor/prodoc-core/`——原因与
升级步骤见 `panel-ui/README.md`。

安装（Panel 的安装器可重复给多个扩展）：

```bash
PANEL_UI_EXTENSIONS="/path/to/agent-module-workspace/panel-ui:/path/to/agent-module-prodoc/panel-ui" \
  bash ~/.local/libexec/echo-agent-panel/update.sh --source /path/to/EchoAgentPanel
```

## 宿主侧接线（EchoAgentCore）

2026-12 起模块以**独立二进制**交付（`modules.toml` 的 `kind = "stdio"` 外部模块），
不再要求 Core 以 git 依赖编入。接线只有四步：

1. 构建并安装二进制（默认即宿主帧协议形态；`--mcp` 是另一个形态）：

   ```bash
   cargo build --release
   install -m 755 target/release/agent-module-prodoc \
     ~/.local/libexec/echo-agent-core/modules/agent-module-prodoc/agent-module-prodoc
   ```

2. `modules.toml` 登记为 stdio 模块并给配置：

   ```toml
   [[module]]
   id = "echo-agent.prodoc"
   kind = "stdio"
   name = "ProDoc 文档群"
   enabled = true
   command = "/root/.local/libexec/echo-agent-core/modules/agent-module-prodoc/agent-module-prodoc"

   [module.config]
   # 空 = 只允许 HOME。不配这一项等于给面板开了一个「读全盘 .md」的口子。
   roots = ["/srv/docs"]
   ```

3. 面板扩展：把 `panel-ui` 构建产物 `dist/` 同步到面板的
   `panel-extensions/echo-agent.prodoc/`（模块经 `panel_ui` 贡献告诉面板加载
   `panel-extensions/echo-agent.prodoc/index.js`）。

4. 模型侧的两个工具仍经 Core 的 `echo-agent.mcp` 客户端模块接入（`agent-module-prodoc --mcp`），
   详见 [宿主接线](document/host.md)与 [MCP 服务形态](document/mcp.md)。

模块经 `InvokeModuleOp { module: "echo-agent.prodoc", method, payload }` 接受 8 条方法；
技能 `prodoc-format` 经能力声明贡献，事件经 `Emit` 上报——进程外形态没有 `Ctx` 服务表。
旧的进程内接线（Core `Cargo.toml` 的 git 依赖、`builtin_modules.rs` 的 `push_module`、
`scripts/update.sh` 的 `expected_ids`）不再需要。

`prodoc_docs` 给的是"点一下就跳到文档图那个节点"的链接：用户在聊天里点，面板切到「文档」
视图并把这个框居中。链路见[定位链接与跳转](document/links.md)。

模块 id 是 `echo-agent.prodoc`（运行期标识，出现在配置 / 面板门控 / 持久化状态里），
**不随 crate 名变**。

## 开发

```bash
cargo test                              # 单元 + 集成（含 CLI 对照，默认 ignore）
cargo clippy --all-targets -- -D warnings
PRODOC_FIXTURE=/tmp/fixture cargo test --test cli_parity -- --ignored --nocapture
```

框架类型（`echo-module`）按 tag 取自 `echo-fabric-arch`，与 Core 根 `Cargo.toml` 保持
同一 tag——同一进程里不能出现两份 `Box<dyn Module>`。本地联调框架改动时，把依赖临时
换成 `path` 即可（`Cargo.toml` 里留了注释掉的写法）。

Panel UI 扩展自己出产物（`panel-ui/` 里有独立 `vite.config.ts` / `vitest.config.ts`），
不必借 Panel 的构建：

```bash
cd panel-ui
npx vite build   # 产物在 dist/，CSS 内联进 index.js
npm test         # vitest，配置见 vitest.config.ts
```

改完把 `dist/` 同步到 Panel 的扩展目录
（`~/.local/libexec/echo-agent-panel/web/panel-extensions/echo-agent.prodoc/`）。

## 许可

MIT
