# vendored 产物的本地补丁

`vendor/` 下两个目录是上游 `DocRenderer` 仓的**构建产物**（不是源码，也不是 npm
依赖），所以给它们打补丁时改的是压缩后的 dist。这里登记每一处补丁，避免升级
vendor 时静默丢失。

升级流程（见 `../../README.md`）覆盖 `index.js` / `index.css` 之前，先确认下面
每一条在新产物里仍然需要；需要就把对应改动重放到新产物上。

三份补丁的失效都有测试兜底：`tests/vendor-patches.test.ts` 给每处留一条文本
断言，覆盖 dist 后 `npm test` 直接红。

## `2026-11-box-title-scale.patch` — 标题占卡片的比例放大

**症状**：默认卡片 220×96 里塞 15px 标题，字只占卡内一小块。缩到 60%（缩放滑块的
常用档）标题就糊了，而框本身还有明显空白——字没占满它该占的地方。

**原因**：字号是被上游**写死**的绝对值，而卡片尺寸可以由作者在参数区声明（`w`/`h`），
也可以默认 220×96。固定 15px 在 220 宽的卡上偏小、在 160 宽的卡上又刚好——一个
不随容器变化的字号，在一组尺寸可变的卡片里怎么取值都是错的。

**补丁内容**（`vendor/prodoc-renderer/index.css`，追加在补丁段末尾覆盖上游值）：

```css
.pd-doc-box{container-type:inline-size;padding:9px 10px}
.pd-doc-box__title{font-size:17px;font-size:clamp(15px,8.65cqw,20px);line-height:1.35}
```

- `container-type:inline-size` 让每张卡成为**它自己的**容器，`cqw` 相对卡片内容盒
  而不是视口——这是「随卡片缩放」能成立的前提。
- `8.65cqw` 在默认卡（内容盒 200px）上正好 17px，即 +13%。
- `clamp` 两端分别是 15px（不比上游更小）与 20px（大卡上别失控）。
- 第一条 `font-size:17px` 是**回退**：运行环境不认识 `cqw` 时整条 clamp 声明被丢弃，
  落到 17px，不会退回 15px。
- 内边距从 `10px 12px` 收到 `9px 10px`：字号变大后可用宽度反而多 4px（196→200），
  净效果是每行少截约 1 个字而不是多截。
- `line-height:1.35`：上游没设，中文两行标题在默认行高（≈1.2）下会挤在一起。

**为什么用容器查询而不是直接写 17px**：用户说的是「文字占卡片的**比例**」，不是
「字号 +2px」。写成绝对值只是把当前的错误换一个数值，作者声明 300 宽的卡时它又
偏小了。

**为什么不改 JS**：字号属于样式，改模板要在渲染循环里按 `w` 算尺寸并写 inline
style，把一条 CSS 规则变成每个框一次计算，还会与用户手调的缩放叠加出错。

**守卫**：`tests/vendor-patches.test.ts` 的 `box-title-scale` 组断言产物 CSS 里
三件事同时成立——容器查询、clamp、回退值；并反向断言上游的 15px 不再是唯一声明
（否则说明覆盖段丢了，而画布照旧能打开）。

## `2026-11-relayout-save.patch` — 分层重排的落盘出口

**症状**：点「🧭 分层重排」后画布变了，但没有任何按钮能把这批坐标写回文件。

**原因**：上游里 `relayouted`（坐标覆盖表）是**纯视图变换**——源码注释写得很
明确：「仅当前视图，不写回文件」。而「💾 保存」只遍历编辑模式的草稿
`pendingDrafts`，重排不碰草稿，所以两条路都不通。

**补丁内容**（`vendor/prodoc-renderer/index.js`）：

1. 新增三个状态：`layoutSavedFlag` / `layoutSavingFlag` / `layoutDoneFlag`
   （后者是前两者的组合 computed，用于模板文案与禁用态）。
2. `setPositionOverride`（产物里叫 `dr`）复位 `layoutSavedFlag`——任何手改坐标
   都让"已保存"失效。
3. `toggleRelayout`（`mr`）在已落盘时短路，不再"恢复坐标"；重排开始时复位标记。
4. 新增 `saveRelayout`：遍历覆盖表，对 `docPath` 非空、且坐标确实与文件不同的
   框调 `writeFramePosition` 写回参数区，逐篇 `requestSave`。
   - 有未保存正文草稿的路径**跳过**：那里只能用磁盘原文当基准，拿它写坐标会把
     草稿里的正文改动一并冲掉。
   - 失败的文件保留在覆盖表里（画布仍是用户看到的样子），只 toast。
5. 模板：重排按钮右侧新增「💾 保存布局」，仅在覆盖表非空且未落盘时出现。

**为什么不直接全量替换成上游新构建**：本机对比过 `DocRenderer` main 的
`dist/index.js`，它**缺**「折叠分组」（本仓后来把整个分组机制删了，见 `drop-group`）与「搜索文档」两处代码（105928B vs 64034B），
说明我们 vendored 的是更晚的版本。全量替换会丢掉这两个功能。

**已知残留**：保存成功后不立即清空覆盖表。Core 的 prodoc 模块在
`SaveProDocFile` 之后只回单文件回执，**不重推 bundle**（CLI 的本地 server 会推
热更新，渲染器假定有这个行为）。清空覆盖表会让画布立刻跳回旧坐标，看起来像
保存失败，所以保留覆盖表、用「✓ 布局已保存」表达状态；下一次重开文档群或刷新
**为什么不直接换上游新构建**：同上一节结论（vendored 的是更晚的版本，缺功能）。

## `2026-11-drop-group.patch` — 删除 `group` 字段

**决定**：文档不再有 `group` 参数，画布上不再有分组区域与超节点。曾经的两条补丁
（`2026-11-group-loose` 的降级、`depth-window` 里对组的裁剪）随之整块消失。

**为什么删**：分组是把「一块不属于任何层次的框」硬塞进分层图，而分层图不认它。

- **布局不知道有组**。求解器的输入只有框与连线，组区域是布局跑完之后按成员包围盒
  补算的。于是「虚线框里只有本组成员」不是保证，只是成员恰好聚在一起时的巧合：
  每层占一整条水平区间，跨 ≥2 层的组必然把中间层的非成员框一起框进去。实测
  68 篇的文档群里 4 个组**全部**跨层，两个覆盖了 87% 的文档——那时「这堆是一组」
  的信息量归零，只剩交错。
- 上一轮打了 `group-loose` 去"降级"（误伤时只留组名 chip），那是**在给一个画不对
  的东西打补丁**。降级后留下的 chip 仍然声称"这些是一组"，而画布上已经看不出边界。
- **折叠成超节点**是它唯一有价值的部分，但它的代价是让图上的框数突然改变语义
  （一个框代表 12 篇），而这份能力要靠"组"这个作者必须手写的字段才能到达。真正
  需要收起的场景（大图读不出骨架）已经由 `maxDepth` 层级窗口覆盖，且不需要作者
  声明任何东西。
- 顺带解决的：作者不必再学一条"组只用在『一个父 + 全部直接子』上"的隐性纪律
  （这条纪律是为了绕开包围盒缺陷而发明的），`check` 也不用再报 `group-scattered`。

**改了哪里**：

- `index.js`：删组解析（`buildDocGraph` 的 `group` 分支）、`groups` 产出、
  `collapseGroups` / `groupNodeId` / `isGroupNodeId` / `computeGroupRegion` /
  `parseGroupEntry` / `buildGroupEntry` / `writeFrameGroup`、超节点伪框进布局、
  `collapsedGroups` prop、折叠/展开按钮、组区域与超节点两段模板、整组拖动与
  尺寸手柄（`ji`/`Mi`/`Pi`/`Fi`/`Ii`/`Li`/`Ri` + `ki`/`Ai`）。
- `index.css`：删 15 条 `.pd-doc-group*` / `.pd-group-node*` 规则与 group-loose 补丁段。
- `search-AsFgefFm.js`（prodoc-core）：删同名实现与导出、`buildDocGraph` 的 groups
  产出、`GROUP_PAD` / `GROUP_LABEL_H` / `GROUP_NODE_PREFIX` 常量；`pure.js` 的导出面
  同步收窄 12 个名字。`groupHitsByDoc` 更名为 `hitsByDoc`——它按 boxId 聚合搜索命中，
  与分组无关，名字是历史误会。
- `check.rs`：删 `multi-group` / `group-scattered` 两条规则、`stats.groups`、
  `layer_depths`（只为 group-scattered 服务）。
- `ProDocPanel.vue` / SKILL / `document/` 全线同步；`document/` 自己的 12 篇文档
  参数区里的 `group:` 也删掉（文档群自己不能再示范一个已删除的字段）。

**守卫**：`tests/vendor-patches.test.ts` 的 `drop-group` 组断言产物里不再出现
`pd-doc-group` / `pd-group-node` / `collapsedGroups` / `groupNodes` / `GROUP_*`，
同时反向断言框、连线、`maxDepth` 过滤仍在；`tests/renderer-smoke.test.ts` 真挂载
渲染器，喂一份带 `group:` 的文档，断言画布上没有分组元素——这是**行为层**的守卫，
文本断言拦不住"解析回来了但模板没删干净"这类半途状态。

## `2026-11-pan-feel.patch` — 画布平移的手感

**症状**：文档图画布「滑动太慢 / 拖不动」——滚轮推一下走得很少，触摸屏与
触控板用手指拖根本不动。

**原因**：渲染器给 `NeumorphismCanvas` 传的是 `infinite: ""`。ui-frame 的
`resolveProp` 语义是 `props ?? 主题配置 ?? 缺省`，空字符串**不是** `null` /
`undefined`，所以不会回落到缺省值——`Boolean("") === false`，画布实际处于
**非** 无限画布模式：

- 平移走 viewport 的原生 `scrollLeft/scrollTop`，带操作系统级的滚动阻尼/加速
  曲线（慢速移动时位移很小），而不是逐事件 1:1 的受控平移；
- ui-frame 的拖拽启动条件里有一条 `pointerType === "touch" && !infinite` 直接
  return——触屏拖动完全无效，只剩原生滚动；
- 渲染器自己的 `Ze` 视口状态从 `getView().panX/panY` 取值，非无限模式下这两个
  恒为 0，于是「视口矩形」永远算在左上角。文档群超过 40 个框时（`ut` 开启虚拟
  化）滚到别处，框会被当作视口外而不渲染——大图上表现为「框莫名消失」。

**补丁内容**（`vendor/prodoc-renderer/index.js`，两处）：

1. `infinite: ""` → `infinite: !0`。画布进入受控平移：`content` 用
   `translate(panX, panY) scale(zoom)`，拖动与滚轮都是逐事件 1:1；触屏拖动同时
   恢复正常（`--infinite` 类还带来 `touch-action: none`）。fit 按钮走
   `contentBounds` 分支，渲染器本来就传了 `content-bounds`，无需额外改动。
2. stage 上新增 `onWheel`（`u[27]` 缓存）：在事件冒泡到 viewport 之前
   `preventDefault + stopPropagation`，自己按 **1.5 倍**调
   `canvasRef.panBy(-deltaX*k, -deltaY*k)`。为什么不用 canvas 内建的滚轮平移：
   它固定在 1:1，用户实测偏慢，而倍率只能在我们自己这层定。

   三个必须保留的细节：
   - `Ctrl` / `Meta` 按下时**直接 return**（那是缩放，拦掉就再也缩放不了）；
   - `textarea` / `input` / `.pd-doc-view` / `.pd-search-body` 内部的滚轮放行
     （那些区域要自己的原生滚动）；
   - `deltaMode === 1 ? 16 : 1`：行模式滚轮（Firefox）要换算成像素。

**已知残留**：`panBy` 只在 `infinite` 生效。这两处改动是配套的——只改倍率不改
`infinite` 会变成「滚轮被拦下来但画布不动」，比原来更糟。`tests/vendor-patches.test.ts`
把这条关系钉住了。

**调手感**：慢就改 `c.panBy(... * 1.5)` 里的 `1.5`，快就往下调。改完必须跑
`npm test`（断言里粘了这个字面量，忘了同步会红）。

**为什么不直接换上游新构建**：同上一节结论（vendored 的是更晚的版本，缺功能）。

## `2026-11-depth-window.patch` — 层级窗口

**症状**：一个 68 篇、7 层的文档群铺开来是 8000+ px 宽（最宽层 30 个框）。看得出
细节，看不出骨架——用户不知道「这几篇同层」「从这条线往下是子文档」，也没有
任何手段先看两级再往里钻。

**原因**：两件事都不存在。分层布局只决定坐标，不画层界（这一半后来由
`2026-11-drop-layer-band` 判定为不该画）；渲染器也没有「只画到
第 N 层」的入口（`files` 是唯一输入，隐藏节点的唯一途径是折叠成组，而那要求文件
里声明一个显式的分组字段）。

**补丁内容**（`vendor/prodoc-renderer/index.js` + `index.css`）：

1. ~~**层带**~~（**已于 `2026-11-drop-layer-band` 移除**）：曾新增 `layerBands`
   computed，从布局后的 `K` 反推每层的 y 区间与篇数，渲染一条淡背景 + 左侧
   `L<depth> · <count>` 标签。保留这段记录是因为它解释了现在的画布为什么是「三条
   水平区间、没有任何横贯全宽的色块」。
2. **层级窗口**：新增 `maxDepth` prop。原来的 `z = t(() => …)` 拆成 `zRaw`
   （解析 + nodeTypes）与 `z`（过滤），过滤保留 `depth < maxDepth` 的框与两端
   都留存的边，并把成员被隐藏的组按剩余成员裁剪。
   - **假值就放行**：面板默认不传 → 完整图，与旧行为一致。
   - **过滤在 `ct`（折叠）之前**：布局真的少算节点，图会重新紧凑，而不是把框
     藏起来留一片空洞。
3. **`+N` 角标**：过滤时顺带统计「from 可见、to 被隐藏」的边数，落在可见框右下角
   显示 `+N`。没有这个角标，用户把层级调低后只看到图变小，分不清下面是「没有」
   还是「没显示」。
4. ~~**点层带收敛**~~（**已移除**）：层带标签曾是按钮，点击 emit `depth-pick`
   （参数 `depth + 1`），面板据此设置窗口。触发器随层带一起删了——没有层带就没有
   `depth-pick` 的来源，留着 emit 声明就是一条没有发送方的死接口。

**为什么不做「按目录折叠」**：那需要把真实文档从 `files` 里移除（渲染器只画
`files` 里的），而 `files` 同时是**编辑保存的 base**——移除会让正文跳转失效、
让保存基准错位。要做得干净必须在渲染器里加「不渲染但仍可见」的节点状态，那是
比这一条大得多的改动。层级窗口解决的是同一个问题（大图不可读）的核心一半。

## `2026-11-drop-layer-band.patch` — 删除层带

**决定**：画布上不再有层带（每层那条横贯全宽的淡背景 + 左侧 `L<depth> · <count>`
标签），也没有点它收敛层级的 `depth-pick` 事件。**层级窗口（`maxDepth` 过滤）与
`+N` 角标保留**——删的是那个视觉元素，不是那项能力。

**为什么删**：层带把布局的中间结果画到了画布上。

- **它不是作者写的东西**。没人声明「这些是第 3 层」，那是分层布局算出来的。布局
  启发式一改，层带位置全变——画布应该只画作者表达的内容（框、连线、分组）。
- **它是横贯全宽的色块**，每层一条，和框、连线抢同一片视觉区域。
- **`L3 · 30` 是编辑者的元数据**。读者在图上要判断的是「这块密不密、那条线往下是
  谁」，不是「这是第几层」。
- **点一下收敛这件事有更便宜的替代**：顶栏「层级」下拉本来就在，且层带上的 `L3`
  与下拉的「前 3 层」是同一个数字的两种写法。

**代价（明确接受）**：层级窗口变成盲选——选「前 2 层」后看不出被藏起来的框原本属于
第几层。留在画布上的提示只有 `+N` 角标（「下面还有 N 篇没显示」），那才是决定「要不要
再往下钻」真正需要的信息。

**改了哪里**：

- `index.js`：删 `layerBands` computed 整块（含排除折叠超节点伪框的分支）、模板里
  stage 最前面的层带渲染、`emits` 里的 `depth-pick`。
- `index.css`：删 3 条 `.pd-layer-band*` 规则。
- `components/ProDocPanel.vue`：删 `pickDepth` 与 `@depth-pick` 绑定。
- `prodoc.ts`：`depthChoices` 的「并入当前值」逻辑**保留**（localStorage 里可能存着
  旧版本点层带留下的非固定档位），只更新注释。

**守卫**：`tests/vendor-patches.test.ts` 的 `2026-11-drop-layer-band` 组断言产物里不再
出现 `layerBands` / `pd-layer-band` / `depth-pick`，同时反向断言 `maxDepth` 过滤、
`hiddenTails` 与 `.pd-doc-box__tail` 仍在——防的是「删多了」，让下拉变成点了没反应的
死控件。

## `2026-11-drop-blocks.patch` — 删除「分块」概念

**决定**：框上不再有 `blocks`（正文 H2 被提取出来的章节条目），因此也没有悬停弹出的
分块面板。理由不是"功能不好用"，而是概念本身站不住：

- **它与正文自带的目录重复**。点开正文右侧已经有 H2/H3 的树，框上的 6 条面板只是同一份
  目录的截断版（`+N 更多分块…` 就是在承认截断）。
- **它占的是最贵的位置**。面板从框底弹出，而框底同时要放四边连接手柄；编辑态必须整体
  隐藏它（`pd-graph-blocks-pop` 在编辑态 `display:none`）——一个"要靠隐藏自己才能和别的
  元素共存"的东西，本身就是布局冲突。
- **它把作者引向错误的目标**。面板条目只有 6 条、只取 H2、只有两行标题，于是"怎么写
  H2 才能塞进面板"成了写作时的隐性约束；而真正决定可读性的是图上的层级结构。
- **触屏上它的行为是特例**：第一下点框展开分块、第二下才进正文（`qr` 状态），与桌面端
  行为不一致——为一个小面板背一套分支。

**补丁内容**：

- `vendor/prodoc-renderer/index.js`：删 `Re()`（H2 提取）、框数据的 `blocks` 字段、
  分块面板模板、面板高度计算与上下弹判定（`hr`/`gr`/`_r`/`vr`）、触屏首点展开分支
  （`qr` / `isTouch`），以及只服务它的四个 vnode 常量与行高常量 `An`。
- `vendor/prodoc-core/search-AsFgefFm.js`：删索引里的 `blocks` / `lowerBlocks`、
  「按章节标题命中」（`kind: "heading"`）分支、以及权重表里的 `heading`。
- `vendor/prodoc-renderer/index.css`：删 12 条 `.pd-doc-blocks-pop*` 规则。

**已知的功能损失（有意）**：搜索不再有章节级命中。用 H2 标题的文字去搜仍然会在全文
（`body`）里命中该文档并高亮，只是不再直接跳到那个标题——那需要另一套只给搜索用的标题
索引，等于把刚删掉的概念换个名字留下。

**为什么不做成"可关闭的选项"**：这是一个渲染元素，不是策略。留一个开关意味着两套模板
分支、两套测试、两种"为什么我这里没有"的排查路径；而它的收益已经被正文目录覆盖。

**升级 vendor 时**：这条补丁是**删除**，重放方式是"在新产物里找 `pd-doc-blocks-pop` 并
清掉同样的东西"，`tests/vendor-patches.test.ts` 里有一条断言钉住"产物里不该再有 blocks"。
