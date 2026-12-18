# vendored 产物的本地补丁

`vendor/` 下两个目录是上游 `DocRenderer` 仓的**构建产物**（不是源码，也不是 npm
依赖），所以给它们打补丁时改的是压缩后的 dist。这里登记每一处补丁，避免升级
vendor 时静默丢失。

升级流程（见 `../../README.md`）覆盖 `index.js` / `index.css` 之前，先确认下面
每一条在新产物里仍然需要；需要就把对应改动重放到新产物上。

每一处补丁的失效都有测试兜底：`tests/vendor-patches.test.ts` 给每处留一条文本
断言，覆盖 dist 后 `npm test` 直接红。**加补丁时必须同时加断言**——没有断言的
补丁等于下次升级时必然丢掉的那一批。

## `2026-11-flow-axis.patch` — 树往哪个方向长

**症状**：文档图被排成自左向右的树（层在 x、兄弟在 y）后，连线仍然「底出顶进」：
父框的线从**下边**出来，绕到子框的**上边**进去，而子框明明在右边。整张图看起来
像一堆乱绕的曲线，读不出父子关系。

**原因**：渲染器把流向**写死**成自上而下。两处具体表现：

- 路由的硬规则是「两框 y 区间不重叠 → 下出上进」（`bezierRouter`）。横向的树里，
  父子在 y 上不重叠是**巧合**（同一行时恰恰重叠），于是一半的边选对、一半选错；
- 分层布局只认「层轴 = y」：`gapX` 排兄弟、`gapY` 分层。点「🧭 分层重排」永远
  得到自上而下的坐标，与手工排好的横向图冲突。

**补丁内容**（`vendor/prodoc-renderer/index.js`）：

1. **判据：从坐标推断流向**（computed `flow`）。流向轴的特征是「**同层的框挤在
   同一处、不同层分开**」，另一个轴上同层的框本身散开。所以比较
   `层间均值跨度 / 层内平均离散`，比值 ≥1.5 倍才算数，不够就退回上游默认。
   不看「x 和 y 谁跨度大」：一个宽而浅的竖树，x 跨度远大于 y，那样判会错。
2. **显式覆盖**：新增 `direction` prop（`"lr"` / `"tb"`）。传了就听它的——推断
   再稳也是猜，得留一个确定的出口。
3. **路由换轴**：`direction: "lr"` 时硬规则改成「两框 **x** 区间不重叠 → 右出左进」；
   y 不重叠的那种情况仍交给自动选边。
4. **重排换轴**：布局函数本身只认「层轴 = y」。转置输入（`w↔h`、`fixedX↔fixedY`、
   `gapX↔gapY`）再转置输出（坐标与虚拟节点拐点），就是「层轴 = x」，不用改算法。
   间距因此仍按真实宽高留：列距 220+80、行距 96+72。

**为什么不给格式加一个 `layout: lr` 字段**：那要求作者知道「这张图是横的」并在
每个文档群里声明一次；而坐标里已经写着了。多一个字段就多一次「声明与坐标不一致」
的失效模式（声明 tb、坐标却排成 lr），而这种不一致没有任何东西能检查。

**守卫**：`tests/renderer-flow.test.ts` 用两份**几何完全对称**的文档图（一竖一横）
真挂载渲染器，断言连线的起点分别在父框的**底边中点**与**右边中点**——文本断言
拦不住这类错误（`direction` 传丢了照样能画，只是线从错的地方出发）。
`vendor-patches.test.ts` 另有三条文本断言，防升级 vendor 时补丁被整体覆盖。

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

**决定**：文档不再有 `group` 参数，画布上不再有分组区域与超节点。为此删掉了
`2026-11-group-loose.patch`（误伤降级——它在给一个画不对的东西打补丁），
`depth-window` 里对组的裁剪也一并去掉。**升级 vendor 时不要再重放 group-loose**：
那条补丁的前提（`group` 字段）已经不存在了。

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

## `2026-12-drop-theme-toggle.patch` — 删掉文档图头部的三态主题开关

**症状**：打开文档群，图头部最右端多出一个三态开关（浅色 / 深色 / 跟随系统）。
它看起来像画布自己的显示设置，点下去改的却是**整个面板**的主题。

**原因**：这一段是上游渲染器自带的 demo 外壳残留——它原本是一个独立演示页，
需要自己管主题，所以工具条尾部挂了 `NeumorphismThemeToggle`。集成进面板后，
面板的顶栏已经有同一个控件（`ThemeToggleButton.vue`，绑的是同一个
`useTheme()`），于是屏幕上出现了**同一个开关的两份**：一份在顶栏（该在的位置），
一份在文档图头部（不该在的位置）。两份还互相同步——在画布里切主题，顶栏那个
跟着变，更让人觉得"这里有个自己的设置"。

**补丁内容**（`vendor/prodoc-renderer/index.js`）：

- 删掉图头部（`pd-graph-header`）末尾那一次 `createVNode(NeumorphismThemeToggle, …)`
  （连同它缓存的 `u[0]` 事件槽）；
- 删掉 `@echolab-auto/ui-frame` 导入里随之不再使用的 `NeumorphismThemeToggle as T`。

**为什么不改成"跟随面板、隐藏控件"**：控件已经绑的就是面板的 `useTheme()`，
不存在"不同步"的问题——它唯一的毛病是**多出来的第二份**。留一个隐藏的挂载点
只是把"多一个控件"换成"多一段死代码"，下次升级 vendor 又得重新判断它到底是
不是还在起作用。

**升级 vendor 时**：在新产物里搜 `NeumorphismThemeToggle`，图头部那次渲染删掉、
导入里的别名一起去掉。`tests/vendor-patches.test.ts` 有两条断言：一条钉"不再
出现这个组件"，一条反向钉"图头部本身还在"（防删过头把工具栏一起删了）。

## `2026-12-focus-node.patch` — 从聊天链接定位到画布上的某一篇

**症状**：agent 在回复里给了一个链接（"点这里看这篇文档的图"），用户点了，
主区切到「文档」、文档群也打开了——但画布停在整张图的全景视图，用户还得自己
在几十个框里找刚才提到的那一篇。

**原因**：渲染器**没有任何"定位/聚焦到某个框"的入口**。它的 props 只有数据
（`files` / `maxDepth` / `direction` …）与两个回调（`saveHandler` /
`deleteHandler`），全文没有 `defineExpose`，拿组件 ref 也调不到东西。缺的其实
不多——`panBy` / `getView` / `getViewportRect` 在它内层的 `NeumorphismCanvas`
上都有，viewer 自己也在用（`fit()` 就是靠它们），只是没有一条从外部递进
"我要看这一篇"的路。

**补丁内容**（`vendor/prodoc-renderer/index.js`）：

1. 新增两个 prop：`focusPath`（要看的相对路径）与 `focusRevision`（版本号，
   让"同一篇再点一次"也能重新居中——切视图到同一个 id 不会重建组件）；
2. 新增 emit `focused`（`path` 或 `null`），告诉宿主"落到了哪篇 / 没找到"；
3. 新增 `locateFocus()`：在**全部框**（不是视口裁剪后的那一批——屏幕外的框
   也必须能找到）里按 `docPath` 查坐标 → 算出"框中心 = 视口中心"要的增量 →
   `panBy` → 高亮 3.2 秒；
4. **被层级窗口藏住时临时放开**：`maxDepth` 把目标框过滤掉的话，怎么平移都
   看不到它（框根本没布局）。此时置 `focusHold`，深度窗口在本次聚焦期间不生效。
   刻意**不改用户的 `maxDepth` 设置**——那是他的阅读偏好，点一次链接不该改掉；
5. 时序：挂在 `fit()` 的 rAF **之后**再等一帧。早一步会被 `fit()` 拉回全景。

**为什么定位要放在 dist 里、而不是让宿主自己算**：坐标只看 `x/y/w/h` 与视图
变换，宿主确实能算；但"哪个框对应哪个 docPath"、框的最终坐标（`K` 里叠了
拖拽偏移）、视口尺寸都只有渲染器自己知道。在宿主复刻一遍等于把渲染器的布局
结果抄成第二份事实——它一改布局，定位就偏。

**升级 vendor 时**：在新产物里搜 `DocGraphViewer` 的 props 块，重放上面五条。
`tests/vendor-patches.test.ts` 有四条断言（props / emit / `locateFocus` 的
三件事 / CSS 高亮），漏一条就红。

## `2026-12-icons.patch` — 把画布里的 emoji 换成 ui-frame 图标

**症状**：文档画布的头部按钮、搜索框、编辑工具栏里全是 emoji：`📚 ProDoc`、
`🔍 搜索`、`✏️ 编辑`、`🗺 返回图`、`💾 保存`、`🧭 分层重排`、`🖱 选择`、
`🔗 连线`、`📄 节点`，还有 `↶ ↷ ✓ ✕ ↗ ⚠️` 这些当图标用的符号字符。

**原因**：渲染器原本是一个独立的演示应用，按钮里放 emoji 最省事。集成进面板后
就与图标规范冲突了——`document/panel/icons.md` 明令禁止用 emoji / 符号字符充当
控件图标，理由是它们**不属于任何一套几何**：字形宽度、基线、粗细都跟着字体走，
各平台渲染出来不一样，也没法跟随 `currentColor` 之外的任何主题细节。

**补丁内容**（`vendor/prodoc-renderer/index.js`）：

1. 从 `@echolab-auto/ui-frame` 多引一个 `NeumorphismIcon`（别名 `NI`）；
2. 加一个模块级 helper `pdI(name, text)` —— 返回 `[图标 vnode, 文本 vnode]`，
   给 `a()` 当 children 用。**几何一行都没在这里画**，全部按名字取注册表；
3. 逐处替换：`book` / `wrench` / `grid` / `search` / `save` / `undo` / `redo` /
   `check` / `eye` / `pencil` / `map` / `warning` / `external` / `close` /
   `pointer` / `link` / `file`；
4. 动态文案那处（`布局已保存 / 恢复坐标 / 分层重排`）图标跟着状态变：
   `check` / `undo` / `grid`；
5. 文案里引用的「💾 保存」「↩ 放弃更改」一并去掉 emoji——按钮已经变成图标，
   文案里再带一个字符就指错了东西。

**为什么不逐个删字符、靠 CSS 画伪元素**：那等于在样式表里再塞一套图标几何，
下次换主题或调线宽时又要改第二遍。

**升级 vendor 时**：在新产物里搜上面那串 emoji 与符号字符，逐个替换成
`pdI(...)` / `s(NI, { name, size })`；头部按钮的 children 从字符串变成数组后，
原来紧跟的 patchFlag（`-1` / `8`）多数要一并去掉。

守卫在 `tests/renderer-smoke.test.ts`：真挂载渲染器，断言头部**不含** emoji 与
符号字符，且**确实渲染出了 svg**（只删字符忘了插组件，按钮会静默变空白——那
两种失败在 DOM 上看起来一样，所以两条都要断言）。测试替身
`tests/stubs/ui-frame.ts` 也补了 `NeumorphismIcon`，同样渲染成真 svg。

## `2026-12-ui-layout.patch` — 画布高度与两条工具栏的对齐

**症状**（三处，都是"看着差一点但说不出哪不对"）：

1. 文档正文滚到底时，右侧的「文档目录」卡片被**切掉一截**——不是滚动问题，是真的
   被裁了；
2. 面板自己的工具栏（文档群名 / 层级 / 检查 / 刷新 / 换目录）与渲染器的头部
   （ProDoc / 搜索 / 编辑 / 返回图）**左沿差 12px**，两条横线上什么都对不齐；
3. 品牌 `ProDoc` 是 17px 粗体，压在 13px 的文档群名下面——**层级反了**：读起来
   像 "ProDoc" 才是这一屏的标题，而真正该被认出来的是"我在看哪个文档群"。

**原因**：

| 症状 | 根因 |
|---|---|
| ① 目录卡被切 | `.pd-graph-viewer{height:100vh}`。渲染器原本是个独立页面，整屏高是对的；嵌进面板后父容器只有"剩余空间"那么高，它却按视口高撑开，超出的部分被祖先的 `overflow:hidden` 裁掉 |
| ② 左沿差 12px | 面板容器有 12px 内距，渲染器头部又有自己的 12px/20px 内距，两层叠加 |
| ③ 层级反 | 品牌字号是演示页时代的取值，从未按"嵌进别人的壳"重新排过 |

**补丁内容**（`vendor/prodoc-renderer/index.css`，只改 5 条规则）：

1. `.pd-graph-viewer` 的 `height:100vh` → `100%`（父级是 flex 项，高度确定）；
2. `.pd-graph-header` 内距 `12px 20px` → `8px 4px`（配合面板侧的全出血，见下），
   间距 16px → 8px；
3. `.pd-graph-brand` 17px/700/主色 → 13px/600/次级色，并改成 inline-flex 好让
   图标与文字基线对齐；
4. `.pd-graph-actions` 间距 14px → 8px，加 `flex-wrap` + 右对齐（窄屏时不撑破）；
5. `.pd-back-btn` 16px 圆角 / `4px 4px 8px` 硬阴影 / `6px 14px` 内距 →
   **胶囊 + 32px 高 + `2px 2px 5px` 柔阴影**，与面板侧的胶囊按钮同一套几何。

**配套改动在面板侧**（`components/ProDocPanel.vue`，不是补丁）：`.prodoc-canvas`
改成全出血（`margin: 0 -12px -12px`），于是渲染器头部的内距直接等于面板栏的内距，
两条横线的左沿落在同一条竖线上；画布本身也白得 24px 宽。

**升级 vendor 时**：在上面五条规则里重新对一遍值。守卫在
`tests/vendor-patches.test.ts` 的「2026-12-ui-layout」一节——五条各一条断言，
CSS 被整体覆盖时会红。

## `2026-12-doc-scroll.patch` — 正文滚不到底

**症状**：点开一个节点看正文，往下滚，**最后一段永远看不到**——滚到底之后内容还
被切着一截；有时干脆没有滚动条，滚轮怎么滚页面都不动。

**原因**（三件事叠在一起，任一条都足以造成这个症状）：

1. **滚动容器靠百分比高度**。`.pd-doc-view{height:100%}` 挂在 `.pd-graph-main`
   下面，中间隔着几层 flex 项。百分比高度只有在**每一环都是确定高度**时才成立；
   只要有一环是 auto，它就退化成内容高——于是容器长到和内容一样高，内部不再
   滚动，多出来的部分被祖先的 `overflow:hidden` 直接裁掉。屏幕上看不到滚动条，
   也滚不动。
2. **侧栏目录的高度上限按视口算**。`.neumorphism-toc{max-height:calc(100vh - 100px);
   position:sticky;top:20px}`。它住在滚动区里，而面板的可用高度远小于视口：目录
   比滚动区还高，sticky 一旦超过滚动区高度就贴不住，它的底部被裁；预留给正文的
   横向空间也随之变形。
3. **滚到头之后滚轮继续传给外层**。没有 `overscroll-behavior`，滚到边界时事件
   冒泡到面板，看起来像"内容还没到底，但页面不动了"。

**补丁内容**：

| 改动 | 为什么 |
|---|---|
| `.pd-doc-view` 从 `height:100%` 改成 `position:absolute;inset:0` | 绝对定位按父级 padding box 定尺寸，不依赖百分比链。父级 `.pd-graph-main` 本来就是 `position:relative` |
| `padding` 20px → `20px 20px 48px` | 最后一行不再贴着容器边（原来只有 20px，滚动到底时几乎顶到边） |
| 加 `overscroll-behavior:contain` | 滚到边界后不再把滚轮传给外层 |
| `.pd-doc-view{container-type:size}` + 目录 `max-height:calc(100cqh - 40px)` | 目录高度跟随**容器**而不是视口。容器查询单位正好表达"滚动区多高我就多高" |
| `.pd-graph-viewer` 补 `min-height:0` | flex 子项默认 `min-height:auto`，内容高时会撑破父容器而不是收缩 |

**顺带修掉一个顺序 bug**：原来有 `.pd-doc-view{padding:20px}` 写在
`.pd-doc-view--editing{padding:0}` **之后**，两者特异性相同、后者被覆盖——编辑
模式一直在用 20px 内距，与 `overflow:hidden` 的意图矛盾。合并成一条后消失。

**配套改动在面板侧**：`.prodoc-canvas` 加 `display:flex` + `overflow:hidden`，
让渲染器根节点靠 flex 拉伸（第二条保险：即使百分比解析失败也不会撑破）。

**升级 vendor 时**：守住五条——`position:absolute` / `inset:0` / 底部 48px /
`overscroll-behavior` / 目录的 `100cqh`。`tests/vendor-patches.test.ts` 的
「2026-12-doc-scroll」一节五条各一断言。

## `2026-12-canvas-marks.patch` — 便签、分组框、小地图与批量移动

**症状**：画布上只有框和连线——想给一簇框**起个名字**（分组）、想**贴一张便签**记下待确认
的事、想把一屏 30 个框**一起挪**，都做不到；只能一个一个拖，或者把标注塞进 `.md` 正文（那
不是图的一部分）。大文档群也没法"先看全貌再跳过去"。

**原因**：这些是**面板侧**的东西，但渲染器不提供任何挂载点：它只认文件内容（框 + `link`），
连"编辑态当前选了哪几个框"都不对外。硬塞进文件模型也不行——便签与分组框不该写进参数区
（那会把"给谁看的辅助标注"变成文档格式的一部分）。

**补丁内容**（`vendor/prodoc-renderer/index.js`）：

1. 在画布根内挂两个面板侧组件（仅文档图视图、未见单篇正文时）：
   - `CanvasMarks`（`components/CanvasMarks.vue`）——便签、分组框、框选多选、批量拖动；
     `editing` = 编辑态 ∧ 选择工具 ∧ 不在保存/布局保存中；
   - `CanvasMap`（`components/CanvasMap.vue`）——右上角小地图；
2. 新增 `canvasScope` prop：渲染器只把它原样转给 `CanvasMarks` 当 localStorage 的键
   （`prodoc:marks:1:<scope>`），自己不用它；
3. 新增 `moveSelection(paths, dx, dy)`：把一批框的**坐标与改写后的参数区文本一次提交**
   （一次撤销；逐框提交会变成 N 步撤销，且每框都复制整张表）；位移判据在组件里（≥3px）；
4. **顺手修两处渲染 bug**：`pd-graph-brand` 与「撤销/关闭」按钮原来是 `u[19] ||= / u[23] ||=`
   的静态 VNode 缓存，里面嵌了动态子节点（图标随状态切换），缓存住就再也不更新；去掉缓存。

**配套改动在面板侧**（不是补丁）：`ProDocPanel` 给 `DocGraphViewer` 传
`:canvas-scope="JSON.stringify([teamId, core, prodoc.root])"`，`:key` 也换成同一个三元组
（渲染器按相对路径存编辑缓存，换根不重建会串内容）。

**升级 vendor 时**：守住三处——`import CanvasMarks` / `canvasScope: String` 这个 prop /
`function moveSelection`。行为守卫在 `tests/renderer-smoke.test.ts`（「整批拖动只产生一次
撤销」「小地图默认收起，展开后显示全部节点」）与 `tests/canvas-marks.test.ts` /
`tests/canvas-map.test.ts`（组件级：按 scope 隔离、反向框选、拖拽偏移、点击节点居中）。

## `2026-12-relation-motion.patch` — 连线动效（并尊重减少动态效果）

**症状**：画一条新连线、拖着一根草线时**没有反馈**——线是突然出现的，拖拽中看不出它跟不跟手；
可作连线目标的框与普通框长得一样；悬停时连接手柄也是硬切出来。

**原因**：上游的连线路由只有"静态画完"这一种形态：没有 `--new` 态、没有草线、没有目标框
的高亮，也没有 `prefers-reduced-motion` 的处理。

**补丁内容**（`vendor/prodoc-renderer/index.css`）：

| 改动 | 为什么 |
|---|---|
| `@keyframes pd-relation-march` + `.pd-relation-draft` | 拖拽中的草线走马灯（0.6s 线性循环） |
| `@keyframes pd-relation-draw` + `.pd-relation--new` | 新建的连线「画出来」一次（`stroke-dashoffset` 从 600 收 0，0.6s） |
| `@keyframes pd-link-target-pulse` + `.pd-doc-box--link-target` | 可作目标的框呼吸（1s 无限） |
| `@keyframes pd-link-handle-pop` + 悬停/聚焦手柄 | 连接手柄弹入（0.25s），四边各错开一点（40ms 步进） |
| `@media (prefers-reduced-motion: reduce)` | 关掉上面所有动画；新连线 `stroke-dashoffset:0;stroke-dasharray:none` 直接显示成实线 |

**升级 vendor 时**：`tests/vendor-patches.test.ts` 的「连线动效」一节盯住四个关键帧名与
reduced-motion 那两块（`@media` 前后各断言一次：正常态**不许**出现 `animation:none`）。
