---
prodoc: true
id: links
title: 定位链接与跳转
---

# 定位链接与跳转

> **定位**：agent 在回复里给一条链接，用户点一下，面板切到「文档」视图并把那篇的框居中。
> 本文讲清三段——**怎么生成**（模块）、**点击怎么被接住**（Panel）、**画布怎么定位**
> （渲染器补丁）。读者：写相关技能的模块作者，与要改跳转行为的前端维护者。

## 全链路

```text
prodoc_docs(op=link)  ← 模块：拼 href + 校验那篇存在（模型侧工具名 mcp__prodoc__prodoc_docs）
   │ 回执是一条 Markdown 链接
   ▼
模型原样放进回复正文
   │ Markdown → HTML（marked + DOMPurify）
   ▼
用户点击 → MarkdownRenderer 拦截 → docLink    ← UI 库：只拦「/ 开头 / . 开头 / .md 结尾」
   ▼
MarkdownLazy → MessageItem → ChatView          ← Panel：三段转发
   │ panelLinkAction(href, {teamId, sessionId, core})
   ▼
prodoc 扩展 hooks.linkAction                   ← 解析 → 落意图 → setMainView
   ▼
ProDocPanel 消费意图 →（必要时换根、等快照）→ :focus-path
   ▼
DocGraphViewer（补丁）→ panBy 居中 + 高亮
```

## 链接的形状

```text
#prodoc/<编码后的绝对根>/<相对路径>.md     带根
#prodoc/<相对路径>.md                     不带根：用当前打开的根
```

形状由两个约束夹出来，都不是风格问题：

| 约束 | 来源 | 违反的后果 |
|---|---|---|
| 以 `.md` 结尾 | 渲染器只拦三类 href | 变成普通链接，走浏览器默认行为 |
| 以 `#` 开头 | DOMPurify 的 URI 白名单只放行 `http(s)` / `mailto` / 相对 / `#` | 自定义协议（`prodoc://…`）的 href 被**整条删掉**：元素还在、点了没反应、日志里一片安静 |

两个约束的交集只有一种写法。**带不带根只看编码后首段是不是 `%2F`**（绝对路径必以 `/`
起始）——不按层数判，`/d/a.md` 这种浅根会被误判成无根。

## 生成：`ProDocDocs` 命令 / `mcp__prodoc__prodoc_docs` 工具

| op | 回执 |
|---|---|
| `list`（默认） | `{root, total, matched, truncated, documents:[{path,title,id,link}]}` |
| `link` | `{root, path, title, id, link}` |

`link` 给的是**完整的 Markdown 链接**（`[标题](#prodoc/…)`），模型原样贴进回复即可。
不让模型自己拼：拼错的表现是用户点了没反应，且任何日志里都没有痕迹。**生成前校验那篇真
的存在**——同一条判断如果留给浏览器，那时用户已经点过了；找不到时报错并给相近候选。

`list` 一次最多 80 篇并显式标 `truncated`：几百行会把上下文吃光，而隐瞒截断会让模型以为
文档群只有这么多篇。

## 接住：Panel 的 `linkAction` 钩子

壳不认识 `#prodoc/…`，只提供一句通用问句：`linkAction(href, context) => boolean`，第一个
返回 `true` 的扩展赢。

| 约束 | 为什么 |
|---|---|
| **同步返回** | 壳在 click 里调用它。异步时 `preventDefault` 的时机已无意义——要异步做的事放在"先决定接不接"之后 |
| 异常算**不认领** | 一个扩展抛错不该把用户的点击吞掉 |
| 没人认领 = 保持现状 | 渲染器已经 `preventDefault` 过，放行也回不去 |

扩展侧只需三步：`parseLink` → `setLinkIntent` → `setMainView`，认出不是自己的链接就返回
`false`。

## 定位：画布怎么把框摆到中间

渲染器原本没有聚焦入口（props 只有数据，也没有 `defineExpose`）。补丁
`vendor/patches/2026-12-focus-node.patch` 加了三样：`focusPath` / `focusRevision` 两个
prop、`focused` 事件、`locateFocus()`（在全部框里查坐标 → 算增量 → `panBy` → 高亮）。

三处容易做错：

1. **查全部框**，不是视口裁剪后的子集。查错集合的表现是"目标恰好在屏幕外时点了没反应"，
   屏幕内一切正常——极难复现。
2. **等一帧**。`fit()` 也排在 rAF 里，早一步会被它拉回全景。
3. **被层级窗口藏住时临时放开**。框没布局就怎么平移都看不到，所以置 `focusHold` 让深度
   窗口本次不生效——但**不改用户的 `maxDepth`**：那是他的阅读偏好。

跳不过去时给一行内联提示（画布上方），安静不动是最坏的结果——用户会以为链接坏了。

## 按钮外观

那条链接在聊天气泡里是一枚药丸按钮（`panel-ui/link-button.css`），不是下划线文字。样式归
模块不归壳：壳不该认识这个前缀，也不该为它准备一套按钮样式。扩展的 CSS 由 `inlineCss`
插件内联进 `index.js`，运行期插进 `<head>`。

**这里没有图标，也不该有。** 链接落在回复正文里——一段 marked 渲染、DOMPurify 净化过的
HTML 字符串，插不进 Vue 组件，所以既拿不到 `NeumorphismButton` 也拿不到 `PanelIcon`。
这条链路上唯一的"插图标"手段就是往标签里塞 emoji，而那正是图标规范明令禁止的（见
`panel/icons.md`）。所以按钮只有文字，靠形状与颜色表达"这是个控件"。

改样式时三件事：

- **值全部走令牌**。`--nm-spacing-*`（含细调档 `6` / `10` / `12`）/
  `--nm-border-radius-*` / `--nm-font-*` / `--nm-transition-*`。唯一的字面量是发丝级
  `1px` 边框（`design-philosophy.md` §七 明文豁免）。`tests/link-intent.test.ts` 有一条
  断言扫 px 字面量——因为 Panel 的 `lint:styles` **只扫它自己的 `web/src`**，扩展仓的
  CSS 不在范围内，规则跨了仓、执行者没跨过去。
- 选择器写**两个属性** `a[href^='#prodoc/'][href$='.md']`。底层的
  `.neumorphism-markdown-content a` 是 0,1,1（hover 0,2,1），单写前缀同分，谁赢取决于
  加载顺序——而扩展的 style 是运行期插的，顺序靠不住。
- 限定 `.msg-item` 之内。画布正文用同一个渲染器，但那里的 prodoc 链接不走 `linkAction`，
  样式化它等于把死控件打扮成可点的。
