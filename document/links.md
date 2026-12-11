---
prodoc: true
id: links
title: 定位链接与跳转
---

# 定位链接与跳转

> **定位**：agent 在回复里写一个链接，用户点一下，面板切到「文档」视图、打开对应文档群、
> 在画布上把这篇文档的框居中高亮。本文讲清这条路的三段：**链接怎么生成**（模块）、
> **点击怎么被接住**（Panel）、**画布怎么定位**（渲染器补丁）。读者：想用这个能力写技能
> 的模块作者，以及要改跳转行为的前端维护者。

## 一次跳转经过谁

```text
模型调 prodoc_docs(op=link)                 ← 模块：拼 href + 校验那篇真的存在
        │  回执里是一条 Markdown 链接
        ▼
模型把它原样放进回复正文
        │  Markdown → HTML（marked + DOMPurify）
        ▼
用户点链接 → MarkdownRenderer 拦截 → emit docLink   ← UI 库：只拦"相对 / .md 结尾"
        │
        ▼
MarkdownLazy → MessageItem → ChatView               ← Panel：三段转发
        │  panelLinkAction(href, {teamId, sessionId, core})
        ▼
prodoc 扩展的 hooks.linkAction                      ← 模块扩展：解析 → 落意图 → 切视图
        │  setMainView('ext:echo-agent.prodoc:docs')
        ▼
ProDocPanel 消费意图 → openRoot（若换了根）→ 等快照
        │  :focus-path / :focus-revision
        ▼
DocGraphViewer（打补丁）→ panBy 居中 + 高亮 3.2 秒
```

## 链接的形状（三个约束叠出来的）

```text
#prodoc/<percent-encoded 绝对根>/<相对路径>.md
#prodoc/<相对路径>.md                        ← 不带根：用面板当前打开的那个
```

三个约束，每一条都不是随便定的：

| 约束 | 来源 | 后果 |
|---|---|---|
| 必须**以 `.md` 结尾** | 渲染器只拦三类 href（`/` 开头、`.` 开头、`.md` 结尾） | 不这样就是普通链接，点了走浏览器默认行为 |
| 必须**以 `#` 开头** | DOMPurify 的默认 URI 白名单只放行 `http(s)` / `mailto` / 相对 / `#` | `prodoc://…` 这类自定义协议会被**整条删掉 href**：元素还在、点了没反应、日志里什么都没有 |
| 根要能带过去 | 用户可能停在另一个文档群上 | 不带根就只能"当前那个"，跨根的链接会定位失败 |

唯一同时满足前两条的写法就是「`#` 开头 + `.md` 结尾」。**不要**把这两条当成可以商量的
风格问题：它们各自对应一个静默失败（点了不动），而那种失败没有报错可查。

### 带不带根怎么区分

编码后的绝对路径**必然以 `%2F` 开头**（绝对路径以 `/` 起始）。所以判别只看首段：

- 首段是 `%2F…` → 带根，解出来是绝对路径；
- 否则 → 不带根，整条都是相对路径。

不按"有几段"判：层数没有上界，`/d/a.md` 这种一层深的根会被误判成"无根"。

## 生成：`ProDocDocs` 命令 / `prodoc_docs` 工具

模型不该自己拼 href——拼错的表现是用户点了下、什么都没发生，而任何日志里都没有痕迹。
所以工具替它拼，**并且在生成前校验那篇文档真的存在**（同样这条判断如果留给浏览器做，
那时用户已经点了）。

| op | 作用 | 回执 |
|---|---|---|
| `list`（默认） | 列文档群的文档，可按 `query` 过滤 | `{root, total, matched, truncated, documents:[{path,title,id,link}]}` |
| `link` | 取某一篇的定位链接 | `{root, path, title, id, link}` |

`link` 回执里的 `link` 是**完整的 Markdown 链接**（`[📄 标题](#prodoc/…)`），模型原样贴进
回复即可。找不到那篇时不生成链接，而是报错并给相近候选（模型写错路径的常见形态是"少写
一级目录"，给候选能一次纠正）。

`list` 一次最多回 80 篇并显式标 `truncated`——几百行清单会把一次回答的上下文吃光，而
隐瞒截断会让模型以为"文档群只有这么多篇"。

## 接住：Panel 的 `linkAction` 钩子

Panel 不认识 `#prodoc/…`（那是模块的业务词汇）。所以壳只提供一个**通用问句**：

```ts
// PanelExtensionHooks
linkAction?(href: string, context: PanelSlotContext): boolean;
```

壳在 `click` 里问每个扩展"这条链接你要接吗"，第一个返回 `true` 的赢。要点：

- **必须同步返回**。壳在 click 事件里调用它；异步处理时 `preventDefault` 的时机已经
  没有意义（浏览器开始导航了）。扩展做异步的事（切视图 → 请求数据）要在"先决定接不接"
  之后开始。
- **异常算不认领**。一个扩展在 click 里抛错不该把用户的这次点击吞掉。
- **都没人认领时保持现状**：渲染器已经 `preventDefault` 过，壳这边放行也回不去——所以
  表现是"不跳"，与这个钩子存在之前一致。

扩展现侧的实现（`index.ts`）：

```ts
function handleLink(href, context) {
  const target = parseLink(href);          // 不是 #prodoc/… → false
  if (!target) return false;
  if (!available(context.teamId)) return false;  // 模块没给这个人生效 → 不接
  setLinkIntent(target);                   // 落意图（取一次即清）
  setMainView('ext:echo-agent.prodoc:docs');
  return true;
}
```

## 定位：画布怎么把那个框摆到中间

渲染器原本**没有任何"聚焦到某个框"的入口**（props 只有数据，没有 `defineExpose`）。
补丁（`vendor/patches/2026-12-focus-node.patch`）加了三个东西：

| 加的东西 | 干什么 |
|---|---|
| `focusPath` / `focusRevision` | 要看的相对路径 + 版本号（"同一篇再点一次"也要重新居中） |
| `focused` 事件 | 告诉宿主"落到了哪篇 / 没找到" |
| `locateFocus()` | 在**全部框**里查坐标 → 算"框中心 = 视口中心"的增量 → `panBy` → 高亮 3.2 秒 |

三处容易做错的地方：

1. **查全部框，不是视口裁剪后的那批**。屏幕外的框在裁剪集合里不存在，查错集合的表现是
   "目标恰好在屏幕外时点了没反应"，屏幕内一切正常——极难复现。
2. **必须等一帧**。`fit()` 也排在 rAF 里，定位早一步就会被它拉回全景视图。
3. **被层级窗口藏住时要临时放开**。`maxDepth` 把目标框过滤掉的话，框根本没布局，怎么
   平移都看不到。此时置 `focusHold` 让深度窗口在本次聚焦期间不生效——但**不改用户的
   `maxDepth` 设置**：那是他的阅读偏好，点一次链接不该改掉它。

## 它长什么样：聊天里的一个按钮

那条链接在聊天气泡里**渲染成一枚药丸按钮**（`panel-ui/link-button.css`），不是一条下划线
文字。样式归模块、不归壳：壳既不该认识 `#prodoc/` 这个前缀，也不该为它准备一套按钮样式
——那会把模块的词汇钉回壳里。扩展的样式由 `vite.config.ts` 的 `inlineCss` 插件内联进
`index.js`，运行期插进 `<head>`。

两处实现细节，改样式时容易踩：

| 细节 | 为什么 |
|---|---|
| 选择器写**两个属性**：`a[href^='#prodoc/'][href$='.md']` | 底层 Markdown 渲染器给正文链接定了 `.neumorphism-markdown-content a`（特异性 0,1,1；hover 0,2,1）。单写前缀选择器与它同分，谁赢取决于样式表加载顺序——而扩展的 style 是运行期插进 `<head>` 末尾的，顺序靠不住。两个属性把分数抬到 0,2,1 / hover 0,3,1，顺带收窄了命中范围 |
| 限定 `.msg-item` 之内 | 文档画布里的正文也用同一个 Markdown 渲染器，而那里的 prodoc 链接**不会**走 `linkAction`（画布里的事件由渲染器自己消化）。样式化它等于把一个死控件打扮成可点的样子 |

按钮用面板的主题变量着色（`--nm-primary-color` / `--nm-text-primary`），跟随明暗主题；
hover 与 `:focus-visible` 都有独立样式（后者是必要的：按钮化之后它看着像控件，只给文字
一个描边不够）。

## 跳不过去的时候

失败必须说出来，安静不动是最坏的结果（用户会以为链接坏了或自己点错了）。四种情况：

| 情况 | 表现 |
|---|---|
| 链接格式不对 | `handleLink` 返回 `false`，不认领（其它扩展 / 默认行为） |
| 那个人格没启用本模块 | 同上，不接 |
| 那个根里没有这篇（已被移动 / 删除） | 画布上方一行提示：`文档群里没有 xxx——它可能已被移动或删除` |
| 还没有可用的文档群 | 一行提示，让用户先选目录；只有一个根时自动用它 |

## 刷新之后为什么不会自动跳

意图是**一次性**的（`takeLinkIntent` 取一次即清）。刷新页面后视图仍停在「文档」，但不会
再定位到某篇——那属于"我上次在看什么"，不是"我刚点了什么"。要恢复"上次看哪篇"是另一个
需求，得单独设计持久化。

## 改动这个行为时要动哪几处

| 想改什么 | 动哪里 | 别忘了 |
|---|---|---|
| 链接的形状 | `links.rs`（生成）+ `link-intent.ts`（解析） | 两处规则必须逐条一致；各有一组对照测试 |
| 按钮的样子 | `panel-ui/link-button.css` | 选择器必须限定 `.msg-item` 且写两个属性（见上一节的两条理由） |
| 工具的参数 / 文案 | `prodoc_tool.rs`（宿主转发壳） | 命令名走常量 `DOCS_COMMAND` |
| 点击怎么被接住 | Panel 的 `registry.ts` + `ChatView.vue` | Panel 要发版 |
| 定位 / 高亮的样子 | 渲染器补丁 + `vendor/patches/README.md` | 必须同时在 `vendor-patches.test.ts` 留断言，否则升级 vendor 会静默丢掉 |
