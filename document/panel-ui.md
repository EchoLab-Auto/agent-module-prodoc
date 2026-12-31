---
prodoc: true
id: panel-ui
title: 面板 UI
---

# 面板 UI

`panel-ui/`：一个入口动作（「文档」）+ 一个 overlay——选文档根 → 拉快照 → 交给 ProDoc 的
`DocGraphViewer` 渲染成文档图画布。

## 入口与懒加载

画布组件走 `defineAsyncComponent`：它把渲染器（布局 / 边路由 / 搜索 / 编辑器）一起带进来，
约 240 KB。面板首屏只需要一个「文档」按钮，没必要为没打开过文档群的人付这份体积。

模块在 `serve.rs` 里经 `panel_ui` 贡献登记，Panel 启动时经 `echo-agent.panel-ui.list`
拿到清单再 `import()`。此前只能靠 `PANEL_UI_EXTENSIONS` 在面板构建期编进产物——改一行 UI
要重建整个面板。

## 数据流

```text
扩展 InvokeModuleOp{module:"echo-agent.prodoc", method:"RequestProDocBundle", payload}
       └─► Core 通用模块调用 ─► prodoc 子进程扫描目录
                                       │
扩展读 state.moduleEvents ◄────────────┘  ModuleEvent{prodoc.bundle}
```

三条读命令（`RequestProDocBundle` / `BrowseProDocDirs` / `ProDocRoots`）的业务输出**全部走模块
事件**；`ModuleInvokeResult` 只有成败回执（失败时由扩展的 `acceptEvent` 复位界面）。这条如果
搞错，表现是「命令发了、界面永远转圈」，而且日志一片安静。

## 为什么按 core+team+root 分键

面板能同时连多个 Core（多上游聚合），同一 Core 下多个 team 也可能配了同名目录。只按 `root`
分键会让它们互相覆盖——表现是「切了上游、画布还是上一个 Core 的文档」，极难从界面上看出来。
所以事件缓存键是三元组。

## 写盘与合并

保存走 `write.ts` 的 `saveFile`：带 `base` 提交 → 冲突时用 vendored 的 `merge3` 自动合并 →
以 `base = 磁盘当前内容` 重发。

**合并刻意留在前端**：CLI 用的就是 `prodoc-core/merge.ts` 这份 diff3，在 Rust 复刻必然语义
分叉（「面板说合并成功、命令行说冲突」）。后端只做「逐字比对 + 原子写」，见
[写盘与冲突](./write.md)。

`merge3` 是动态 `import()`：只有真出现「磁盘被外部改过」时才加载那 6 KB。

## vendored 目录

| 目录 | 内容 | 来源 |
|---|---|---|
| `vendor/prodoc-renderer/` | `index.js` + `index.css` + 精简 `index.d.ts` | `DocRenderer/packages/prodoc-renderer/dist` |
| `vendor/prodoc-core/` | `pure.js` + 依赖 chunk + 精简 `pure.d.ts` | `DocRenderer/packages/prodoc-core/dist`（只用 `merge3`） |

`vendor/` 是构建产物，给它们打的补丁记在 `vendor/patches/`（每处含症状、原因与升级时如何
重放）。**升级覆盖 dist 之前先读那份 README**，否则补丁会静默丢失。

## 画布平移的手感

`2026-11-pan-feel` 补丁做两处改动（细节见 `vendor/patches/README.md`）：

- **受控平移**：渲染器原本给画布传 `infinite: ""`，而 `resolveProp` 语义是
  `props ?? 配置 ?? 缺省`——空串不回落到缺省，`Boolean("")` 为 false，画布实际走原生
  `scrollLeft`。原生滚动带系统阻尼/加速曲线（慢速移动位移很小），且 ui-frame 对
  `pointerType === "touch"` 在非无限模式下直接不启动拖拽——触屏拖不动。改成布尔 `true`
  后是逐事件 1:1 的 `translate(panX, panY)`。
- **滚轮倍率**：stage 自己做 `onWheel`（冒泡到 viewport 之前拦下），按 1.5 倍调
  `panBy`；`Ctrl`/`Meta` 放行给缩放，`textarea`/`input`/`.pd-doc-view` 放行给原生滚动。

渲染器的视口矩形（虚拟化裁剪用）读的是 `getView().panX/panY`，非无限模式下这两个恒为 0，
所以「受控平移」这条同时修掉了大文档群（> 40 框）滚到别处后框被裁掉的隐患。

## 层级窗口

大文档群（68 篇 / 7 层 / 最宽 30 框 / 8000+ px 宽）的问题是**看得出细节、看不出骨架**。
本地补丁 `2026-11-depth-window`（细节见 `vendor/patches/README.md`）给渲染器加了
`maxDepth` prop，只保留 `depth < maxDepth` 的框与边：

- 缺省（面板不传）放行全部，与旧行为一致；
- 过滤发生在布局之前，所以布局真的少算节点——图会重新紧凑，不是藏框留空洞；
- 可见框右下角显示 `+N`：还有多少篇子文档被层级藏起来。没有它，用户把层级调低后只
  看到图变小，分不清下面是「没有」还是「没显示」。

面板侧：顶栏「层级」下拉（全部 / 前 2 / 3 / 4 / 6 层），值存 localStorage；选项里会
动态带上「当前值」——localStorage 里可能存着旧版本留下的、不在固定几档里的值，不并入
的话触发器显示空白，看起来像坏了。

### 曾经有层带，现在没有了

第一版还给每层画了一条淡背景带、左侧标 `L3 · 30`（层号 · 该层篇数），标签可点、点一下
把窗口收到该层。后来删掉了（`2026-11-drop-layer-band`），理由是**它把布局的中间结果画到
了画布上**：

- 作者没声明「这些是第 3 层」，是布局算的。层带的位置随布局启发式变化，不是文档内容；
- 它是横贯全宽的色块，每层一条，和框、连线抢同一片视觉区域；
- `L3 · 30` 是编辑者才关心的元数据，读者在图上读到的是位置，不是层号；
- 它和「正文目录」那类东西一样，属于「不占位置也能得到的信息」。

代价说清楚：层级窗口现在是**盲选**——选「前 2 层」后看不出被藏起来的框原本属于第几层。
留在画布上的提示只有 `+N` 角标（「这个框下面还有 N 篇没显示」），那才是判断「要不要再
往下钻」真正需要的信息。

### 下拉为什么是自绘的

初版用的是原生 `<select>`，用户实测反馈「下拉菜单没有渲染」。原生控件的三个坑叠在一起：

- `appearance: none` 去掉默认箭头后，在等距扁平的面板里看起来像一行纯文字；
- **弹出层由浏览器原生绘制，颜色不受组件控制**——`color: inherit` 进了原生 popup，
  深色主题下选项与背景同色，列表看起来是空的；
- `option` 无法带计数或说明。

现在是「按钮触发器 + `role="listbox"` 列表」，前景/背景色都显式给定，绝不靠继承。
收起靠 `document` 上的 click 监听而不是 `blur`：列表是触发器的**兄弟节点**，`blur` 会在
点到选项之前就把列表收掉（选项永远点不到）。

`tests/panel-render.test.ts` 用 happy-dom + `@vue/test-utils` 真挂载组件、真点开列表，断言
5 个选项的**文字**都在 DOM 里、选中后 `maxDepth` 真的传到了画布、点别处能收起——纯函数
测试与 SSR 都证明不了这三件事。

## 正文滚动

点开节点看到的正文是一个**独立滚动区**（`.pd-doc-view`），不是整页滚。它踩过三个坑，
都在 `2026-12-doc-scroll` 补丁里：

| 坑 | 表现 | 修法 |
|---|---|---|
| 滚动容器用 `height:100%` | 百分比高度只要有一环 flex 项是 auto 就退化，容器长到内容高、被祖先 `overflow:hidden` 裁掉——**没有滚动条也滚不动** | `position:absolute;inset:0`，按父级 padding box 定尺寸，不依赖百分比链 |
| 侧栏目录 `max-height:calc(100vh - 100px)` | 按视口算，而它住在滚动区里；面板可用高度远小于视口，目录比滚动区还高，sticky 贴不住、底部被裁 | `container-type:size` + `100cqh`，跟随容器 |
| 没有 `overscroll-behavior` | 滚到边界后滚轮传给外层，像"内容没到底但页面不动了" | `contain` |

正文底部留 48px 内距，最后一行不贴边。

> 这类问题的共同点是**没有一个报错**：布局不会抛异常，只是"差一点"。所以每条都配了
> CSS 文本断言（`tests/vendor-patches.test.ts`），vendor 被整体覆盖时会红。

## 版面：两条工具栏怎么排

这一屏有**两条横栏**，各管一件事，别指望合并：

| 栏 | 内容 | 归属 |
|---|---|---|
| 面板栏 | 文档群名 + 全路径 + 摘要徽标；层级 / 检查 / 刷新 / 换目录 | 本仓 |
| 渲染器头部 | 品牌 + 当前文档标题；搜索 / 编辑 / 返回图 | vendored（`2026-12-ui-layout` 补丁） |

三处容易做错的地方，都在补丁台账里：

- **画布高度按容器、不按视口**。`height:100vh` 是渲染器当独立页面时的写法，嵌进
  面板会让它比可用区域高、底部被祖先 `overflow:hidden` 裁掉（表现为右侧目录卡被切）。
- **两条栏的左沿要落在同一条竖线上**。面板容器有内距，渲染器头部也有自己的内距，
  两层叠加就差一截。解法是画布全出血（`.prodoc-canvas` 负 margin 抵消父级内距），
  于是渲染器那条内距直接等于面板栏的。
- **层级别反**。文档群名是这一屏的身份，品牌只是"这是谁画的图"。原来品牌 17px
  粗体压在 13px 的群名上面，读起来像品牌才是标题。

## 图上的图标

画布头部、搜索框、编辑工具栏的图标全部来自 ui-frame 注册表（`NeumorphismIcon`），
不是 emoji——这是 `2026-12-icons` 补丁做的（见 `vendor/patches/README.md`）。

渲染器是 vendored 产物，它本来就 import 了 `@echolab-auto/ui-frame`，所以这里只是
**多用了一个导出**，没有引入新依赖。逐处替换集中在 `index.js`，用一个小 helper
`pdI(name, text)` 把「图标 + 文字」拼成 children。

守卫在 `tests/renderer-smoke.test.ts`：真挂载渲染器后断言头部既不含 emoji/符号字符、
也确实渲染出了 svg——**两条都要**，因为"只删字符忘了插组件"在 DOM 上看起来同样干净
（按钮变空白）。

## 从聊天链接跳进来

正文里的定位链接由 `hooks.linkAction` 接住：解析 → 落一次性意图（`link-intent.ts` 的单槽
+ 版本号）→ `setMainView`。视图消费意图，必要时先 `openRoot`，快照到达后把 `focusPath` 交给
画布（渲染器需要 `2026-12-focus-node` 补丁）。

与"普通打开"唯一的差别是**换根要等快照**：在旧快照上找属于新根的路径必然找不到，所以意图
先挂成 `pendingFocus`，等 `entry.loading` 转 false 再消费。链路与失败处理见
[定位链接与跳转](./links.md)。

## 构建与测试


在 `panel-ui/` 目录里自己构建与测试（扩展不再是面板构建的一部分，运行期由 Panel 按
Core 登记的路径 `import()`）：

```bash
cd panel-ui
npx vite build   # 固定产物 dist/index.js + 带 hash 的 chunk
npm test         # vitest，配置见 panel-ui/vitest.config.ts（纯函数层，不需要 DOM）
```

`panel-extension.json` 只声明 `id` 与入口（`index.ts`）；产物落在 `panel-ui/dist/`，由部署
脚本复制到 Panel 静态目录的 `panel-extensions/echo-agent.prodoc/`。

`npm test` 里有一组 `tests/vendor-patches.test.ts`：它读 `vendor/` 的产物文本、逐条断言
每条补丁还在（并检查 `vendor/patches/` 的 `.patch` 文件与 README 一节一一对应）。升级 vendor
覆盖 dist 后这些断言会直接红——否则失效方式是静默的（画布照旧能打开，只是行为退回上游默认）。

## 画布上的标注与小地图

两样**不是渲染器原生**的东西（补丁 `2026-12-canvas-marks`）：

| 组件 | 做什么 | 存哪 |
|---|---|---|
| `components/CanvasMarks.vue` | 便签 + 分组框 + 框选多选 + 批量移动 | localStorage，键 `prodoc:marks:1:<canvasScope>` |
| `components/CanvasMap.vue` | 右上角小地图（点节点 / 空白处移动画布） | 不存 |

- **`canvasScope`**：`ProDocPanel` 传 `JSON.stringify([teamId, core, prodoc.root])`，渲染器原样
  转给 `CanvasMarks` 当键。与事件缓存同一个三元组（见「为什么按 core+team+root 分键」）：
  多上游 / 多根下同名的路径不能共用一份标注；
- 只在**编辑态 + 「选择」工具**下可操作（`editing` 还要求不在保存中）；查看或不编辑时不挡画布；
- 「分组」要求选中 ≥2 个框：得到一个围住成员的虚线框 + 可改标题；「移动」整组拖（成员缺一即
  禁用），「解散」删掉它；拖框 / 拖组都会向渲染器发**一次** `move(paths, dx, dy)`，由
  `moveSelection` 批量改坐标与参数区文本（位移不足 3px 不算拖拽）；
- 标注**不写进 `.md`**：换机器 / 换浏览器就没了；localStorage 不可用时工具条显示「标注未持久
  保存」，没有 scope 时显示「标注仅本机」；
- `:key` 也换成同一个 `JSON.stringify([teamId, core, prodoc.root])`——渲染器内部按**相对路径**
  存编辑缓存，换根（或换 Core）不重建实例，新根的 `index.md` 会被旧根同名文件的编辑内容覆盖。

## 扫描不完整的提示

`entry.skipped` 或 `entry.truncated` 非空时，画布上方出 `details.prodoc-skipped`：

- 摘要：`truncated` 时「扫描提前停止，未载入总数未知 · N 条跳过记录」，否则「扫描不完整 · N 条」；
- **停止原因优先**：截断时 `skipped` 的最后一条才是停止原因（约定见 [扫描与上限](./scan.md)），
  组件只重排展示（把它提到最前），不改快照本身；
- 记录多了分批：首屏 50 条 + 「显示更多」每次 +50；输入框按**路径或原因**筛选（大小写不敏感），
  `Esc` 清空筛选；
- 扫描完整时这个块整个不渲染，不占画布空间。

## 事件消费不能看长度

`state.moduleEvents` 是**所有模块共用**的 200 条滚动缓冲：填满之后 `length` 恒为 200。
早先按 `watch(() => state.moduleEvents.length)` 消费，一旦填满就再也不触发——新快照永远
不应用，换目录后画布卡在「正在扫描文档目录…」。现在看**头元素引用**（新事件总是
`unshift` 到头部），并补一次首跑但不据此恢复上次的根。
