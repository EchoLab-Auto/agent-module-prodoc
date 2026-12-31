//! ProDoc 文档群模块的 Panel UI 扩展入口。
//!
//! 一个入口动作（「文档」）+ 一个 overlay：选文档根 → 拉快照 → 交给 ProDoc 的
//! `DocGraphViewer` 渲染。
//!
//! ## 数据怎么流动
//!
//! ```text
//! 扩展 InvokeModuleOp{module, method:"RequestProDocBundle", payload}
//!        └─► Core 通用模块调用 ─► prodoc 模块扫描目录（独立子进程）
//!                                       │
//! 扩展读 state.moduleEvents ◄───────────┘  ModuleEvent{prodoc.bundle}
//! ```
//!
//! 模块 2026-12 起是进程外（stdio）形态，只能用通用调用通道 `InvokeModuleOp`
//! 寻址；**内容仍走模块事件**（`prodoc.bundle` 等），命令只回执成/败
//! （失败回执 `ModuleInvokeResult` 由本扩展的 `acceptEvent` 收下并复位界面）。
//!
//! ## 为什么按 core+team+root 分键
//!
//! 面板能同时连多个 Core（多上游聚合），同一 Core 下多个 team 也可能配了同名
//! 目录。只按 root 分键会让它们互相覆盖——表现是"切了上游、画布还是上一个
//! Core 的文档"，极难从界面上看出来。

import { defineAsyncComponent, reactive, watch } from 'vue';
import {
  currentTeam,
  definePanelExtension,
  registerPanelExtension,
  setMainView,
  state,
  teamModuleEnabled,
  type PanelAppContext,
} from '@echo-agent/panel';
// 画布组件**懒加载**：它把 ProDoc 的渲染器（布局 / 边路由 / 搜索 / 编辑器）
// 一起带进来，约 240 KB。面板首屏只需要一个「文档」按钮，没必要为没打开过
// 文档群的人付这份体积——所以走 `defineAsyncComponent`，rollup 会切成独立 chunk。
const ProDocPanel = defineAsyncComponent(() => import('./components/ProDocPanel.vue'));
import {
  MODULE_ID,
  type ProDocBundleEvent,
  type ProDocDirsEvent,
  type ProDocReportEvent,
  type ProDocRoot,
  bundleKeyOf,
  collectProDocEvents,
} from './prodoc';
import { invokeProdoc } from './invoke';
import { dispatchWriteAcks } from './write';
import { parseLink, setLinkIntent } from './link-intent';
// 聊天正文里那条链接的**按钮外观**。样式必须内联进 JS（浏览器原生 ES 模块
// 不支持 `import "x.css"`），由 `vite.config.ts` 的 inlineCss 插件在构建期
// 从产物里抽出来、运行期插进 `<head>`——所以这里 import 一下就够了，不需要
// 任何运行期代码。为什么样式归模块见该文件头部。
import './link-button.css';

/** 一个文档根的当前状态。 */
export interface ProDocEntry {
  /** 相对路径 → 全文（`DocGraphViewer` 要的形状）。 */
  files: Record<string, string>;
  /** 被跳过的条目（超限 / 非 UTF-8 / 读失败）。 */
  skipped: Array<{ path: string; reason: string }>;
  /** 错误文案（非空时不渲染画布，显示错误条）。 */
  error: string | null;
  docs: number;
  bytes: number;
  truncated: boolean;
  /** 已发命令、还没收到快照。 */
  loading: boolean;
  core: string;
}

/**
 * 扩展的全局状态。
 *
 * 放模块顶层而不是组件里：overlay 关闭再打开应该回到同一个文档根，而不是
 * 空白。但**不**持久化到 localStorage——文档以磁盘为准，缓存会在磁盘改动后
 * 显示旧内容，那比"重开要再点一次目录"糟得多。
 */
export const prodoc = reactive({
  /** 当前打开的文档根（null = 还没选）。 */
  root: null as string | null,
  /** `core|team|root` → 状态。 */
  entries: {} as Record<string, ProDocEntry>,
  /** 可打开的根（来自 `prodoc.roots`；`label` 由模块保证不重名）。 */
  roots: [] as ProDocRoot[],
  /** 生效上限（界面上说明"最多 2000 篇"这类）。 */
  caps: { max_files: 0, max_file_bytes: 0, max_total_bytes: 0 },
  /** 目录选择器的当前层（null = 根列表）。 */
  browsePath: null as string | null,
  /** 目录选择器的条目。 */
  browseEntries: [] as Array<{ name: string; path: string; is_dir: boolean }>,
  /** 目录选择器里的根列表（浏览事件也带一份）。 */
  browseRoots: [] as ProDocRoot[],
  /** `core|team|root` → 最近一次检查报告。 */
  reports: {} as Record<string, ProDocReportEvent>,
  /** 已发检查命令、还没收到报告。 */
  checking: false,
});

/**
 * 上次打开的文档根（按 `core|team` 分键）。
 *
 * 只存**路径**，不存内容：内容是磁盘的事实，缓存它会在磁盘改动后显示旧数据；
 * 而"我上次在看哪个目录"是纯界面状态，重开面板回到原地才符合预期。
 *
 * 用 `localStorage` 而不是后端：这是每台设备 / 每个浏览器各自的偏好，跟着
 * Core 走反而怪（换台机器打开不该跳到别人看过的目录）。
 */
const LAST_ROOT_KEY = 'prodoc.last-root';

function lastRootMap(): Record<string, string> {
  try {
    const raw = localStorage.getItem(LAST_ROOT_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, string>) : {};
  } catch {
    // 隐私模式 / 存储被禁用：当作没有记忆，别让扩展崩掉。
    return {};
  }
}

function rememberRoot(teamId: string | null, core: string | null, root: string | null): void {
  try {
    const map = lastRootMap();
    const key = bundleKeyOf({ team_id: teamId, core, root: root ?? '' }).split('|').slice(0, 2).join('|');
    if (root) map[key] = root;
    else delete map[key];
    localStorage.setItem(LAST_ROOT_KEY, JSON.stringify(map));
  } catch {
    // 同上：写不进去不影响本次会话。
  }
}

function recallRoot(teamId: string | null, core: string | null): string | null {
  const map = lastRootMap();
  const key = bundleKeyOf({ team_id: teamId, core, root: '' }).split('|').slice(0, 2).join('|');
  return map[key] ?? null;
}

/**
 * 忘掉上次打开的根（用户按了「换目录」）。
 *
 * 必须**同时**清 localStorage：`prodoc.roots` 事件到达时，只要内存里的
 * `root` 为空就会用这份记忆自动重开目录。只清内存不清记忆，表现是
 * 「点了换目录、刚回到选择界面就被弹回原来的目录」——用户换不了目录。
 */
function forgetRoot(teamId: string | null, core: string | null): void {
  rememberRoot(teamId, core, null);
}

/** 门控：模块启用（team 没关它）。 */
/** 主区视图 id（`mainViews[0].id` 的完整形式，壳的命名空间规则见 `mainViewId`）。 */
const DOCS_VIEW = 'ext:echo-agent.prodoc:docs';

/**
 * 聊天正文里的一条链接被点了——是不是"跳到文档图某一篇"。
 *
 * ## 同步返回 `true`，异步做事
 *
 * 壳在 click 事件里同步调用本函数：返回 `false` 它就当没人管（链接的默认行为
 * 在渲染器里已经 `preventDefault` 掉了，回不去）。所以这里**先决定接不接**，
 * 再开始切视图——切视图本身是同步的，取数据在后面（`openRoot` 发命令、
 * 快照走事件）。
 *
 * ## 认领条件
 *
 * 只认 `#prodoc/…` 且当前人格**允许用这个模块**。门控在这里再判一次是必要的：
 * 消息可能来自另一套配置下的历史，而"跳过去发现没有文档入口"比不跳更糟。
 */
function handleLink(href: string, context: { teamId: string | null }): boolean {
  const target = parseLink(href);
  if (!target) return false;
  if (!available(context.teamId)) return false;
  // 先落意图再切视图：视图组件可能在 setup 里就读（首次进入），也可能
  // 已经挂着等 watcher（重复点击）。
  setLinkIntent(target);
  setMainView(DOCS_VIEW);
  return true;
}

function available(teamId: string | null): boolean {
  const team = teamId === null
    ? currentTeam(state)
    : state.teams.find((item) => item.id === teamId) ?? null;
  return !!team && teamModuleEnabled(team, 'echo-agent.prodoc');
}

function emptyEntry(core: string): ProDocEntry {
  return {
    files: {},
    skipped: [],
    error: null,
    docs: 0,
    bytes: 0,
    truncated: false,
    loading: false,
    core,
  };
}

/** 当前 root 的键（没选 root 时 null）。 */
export function activeKey(teamId: string | null, core: string | null): string | null {
  if (!prodoc.root) return null;
  return bundleKeyOf({ team_id: teamId, core, root: prodoc.root });
}

/** 当前 entry（不存在时 null；调用方自己决定要不要空态）。 */
export function activeEntry(teamId: string | null, core: string | null): ProDocEntry | null {
  const key = activeKey(teamId, core);
  return key ? prodoc.entries[key] ?? null : null;
}

/** 打开某个文档根。 */
export function openRoot(teamId: string | null, core: string | null, root: string): void {
  const key = bundleKeyOf({ team_id: teamId, core, root });
  const previous = prodoc.entries[key] ?? emptyEntry(core ?? '');
  prodoc.entries[key] = { ...previous, loading: true, error: null };
  prodoc.root = root;
  rememberRoot(teamId, core, root);
  // 换根之后旧的"检查中"状态不属于新根——不复位的话「检查」按钮会一直显示
  // 忙碌，而那个报告的请求其实早就不作数了。
  prodoc.checking = false;
  const sent = invokeProdoc('RequestProDocBundle', { team_id: teamId, root }, core);
  // 发不出去（未连接 / 多上游下解析不出目标）时必须回滚 `loading`：否则
  // 画布永远停在「正在扫描文档目录…」，看起来像"换目录没反应"。
  if (!sent) {
    prodoc.entries[key] = {
      ...prodoc.entries[key],
      loading: false,
      error: '命令未发送：未连接到 Core，或无法确定运行区域',
    };
  }
}

/**
 * 关掉当前根、回到目录选择（「换目录」按钮）。
 *
 * 与直接写 `prodoc.root = null` 的区别只有一条，但很关键：这里会清掉
 * localStorage 的「上次打开的根」。`prodoc.roots` 事件到达时若内存里的根为空，
 * 扩展会用那份记忆自动重开——不清的话，用户点完「换目录」会被立刻弹回原目录。
 */
export function closeRoot(teamId: string | null, core: string | null): void {
  prodoc.root = null;
  prodoc.checking = false;
  forgetRoot(teamId, core);
  browse(core, null);
}

/** 重新拉一次当前根（磁盘改过之后手动刷新用）。 */
export function refresh(teamId: string | null, core: string | null): void {
  if (prodoc.root) openRoot(teamId, core, prodoc.root);
}

/**
 * 写操作之后**静默**重拉当前根的快照（不置 `loading`）。
 *
 * 为什么需要：`prodoc.entries[key].files` 是画布渲染用的快照，此前保存/
 * 删除后只有画布自己的编辑缓存是新的；切走主视图再回来（宿主 `v-if` 卸载
 * 后重挂载）就用旧快照重绘，刚保存的内容像被回滚——只能点「刷新」或 F5。
 * 不用 `refresh()`（它会置 `loading: true`，整块画布闪一屏加载态）。
 */
export function refreshAfterWrite(teamId: string | null, core: string | null): void {
  if (!prodoc.root) return;
  invokeProdoc('RequestProDocBundle', { team_id: teamId, root: prodoc.root }, core);
}

/** 请求根列表。 */
export function requestRoots(core: string | null): void {
  invokeProdoc('ProDocRoots', {}, core);
}

/** 跑一次文档图检查（报告走事件，不占回执）。 */
export function check(teamId: string | null, core: string | null): void {
  if (!prodoc.root) return;
  prodoc.checking = true;
  const sent = invokeProdoc('ProDocCheck', { team_id: teamId ?? undefined, root: prodoc.root }, core);
  // 同 `openRoot`：命令没发出去就复位，否则「检查」按钮永远显示忙碌。
  if (!sent) prodoc.checking = false;
}

/** 当前打开的根的显示信息（顶栏用；找不到时回落成路径本身）。 */
export function activeRoot(core: string | null): ProDocRoot | null {
  void core;
  if (!prodoc.root) return null;
  const known = prodoc.roots.find((item) => item.path === prodoc.root);
  return known ?? { label: prodoc.root, path: prodoc.root, hint: prodoc.root };
}

/** 当前根的检查报告（没有则 null）。 */
export function activeReport(teamId: string | null, core: string | null): ProDocReportEvent | null {
  const key = activeKey(teamId, core);
  return key ? prodoc.reports[key] ?? null : null;
}

/** 请求目录选择器的一层（`path = null` = 根列表）。 */
export function browse(core: string | null, path: string | null): void {
  invokeProdoc('BrowseProDocDirs', { path }, core);
}

/** setup 时赋值；hooks.resync 没有 context 参数，只能经它转一次。 */
let resyncProdoc: () => void = () => {};

/** setup 时记下的上下文：`acceptEvent` 没有参数，失败复位时要取当前 team。 */
let lastContext: PanelAppContext | null = null;

function setup(context: PanelAppContext): void {
  lastContext = context;
  resyncProdoc = () => {
    // 丢帧 / 手动重载：根列表与当前根的快照都重拉一份（静默，不置 loading）。
    requestRoots(context.core.value);
    refreshAfterWrite(context.teamId.value, context.core.value);
  };
  // 消费模块事件。
  //
  // **不能看 `length`**：`state.moduleEvents` 是 200 条的**滚动**缓冲
  // （`MODULE_EVENT_CAP`），填满之后长度恒为 200，`watch(length)` 再也不触发
  // ——新快照永远不应用，画布卡在「正在扫描文档目录…」，表现就是"换目录换不
  // 过去、刷新也没反应"。而这条缓冲是**所有模块共用**的，subagent / shell
  // 持续发事件，200 条很快满。
  //
  // 新事件总是 unshift 到头部，所以看**头元素的引用**：每个事件都是新对象，
  // 引用必然变化；缓冲满与不满都成立。每次仍从头扫全表（≤200 条，代价可忽略），
  // 按键去重取最新一份。
  //
  // 补一次首跑（扩展可能在事件已到达之后才注册）：只填充列表与快照，
  // **不**据此自动恢复上次的根——那是历史事件，里面的根现在可能已不可打开。
  consumeEvents(context, false);
  watch(
    () => state.moduleEvents[0],
    () => consumeEvents(context, true),
  );

  // 连上之后拉一次根列表：扩展加载早于连接完成是常态，切 Core 要重拉。
  watch(
    [() => state.connected, () => context.core.value],
    ([connected, core]) => {
      if (!connected) return;
      requestRoots(core ?? null);
      // 已选过 root 时顺手刷新一次：断线重连后画布不该停在旧内容。
      if (prodoc.root) openRoot(context.teamId.value ?? null, core ?? null, prodoc.root);
    },
    { immediate: true },
  );
}

/**
 * 把当前事件流应用到状态（幂等：重复消费只是重写同样的内容）。
 *
 * `restoreRoot` 控制「按记忆自动打开上次的根」这一条：只有**新到达**的
 * `prodoc.roots` 才允许触发它。
 */
function consumeEvents(context: PanelAppContext, restoreRoot: boolean): void {
  const { bundles, errors, roots, dirs, acks, reports } = collectProDocEvents(state.moduleEvents);
  for (const report of reports) {
    prodoc.reports[bundleKeyOf(report)] = report;
    prodoc.checking = false;
  }
  // 写回执按 request_id 派发（见 `write.ts`）：保存/删除的 Promise 在等它。
  dispatchWriteAcks(acks);
  for (const bundle of bundles) applyBundle(bundle);
  for (const error of errors) applyError(error);
  if (roots) {
    prodoc.roots = roots.roots;
    // 恢复上次打开的根——但**只在它仍允许访问时**：配置可能已经删掉了
    // 那个目录，硬恢复会让画布直接报"必须在允许范围内"。
    //
    // 用户按过「换目录」时记忆已被清掉（`forgetRoot`），这里自然不再恢复——
    // 否则一次 roots 事件就能把刚退出的用户弹回原目录。
    const remembered = recallRoot(context.teamId.value ?? null, context.core.value ?? null);
    if (restoreRoot && !prodoc.root && remembered && roots.roots.some((item) => item.path === remembered)) {
      openRoot(context.teamId.value ?? null, context.core.value ?? null, remembered);
    } else if (prodoc.root && !roots.roots.some((item) => item.path === prodoc.root)) {
      // 当前打开的根已从配置里移除：退出来并说明，而不是继续用旧快照。
      prodoc.root = null;
    }
    if (roots.caps) {
      prodoc.caps = {
        max_files: roots.caps.max_files ?? 0,
        max_file_bytes: roots.caps.max_file_bytes ?? 0,
        max_total_bytes: roots.caps.max_total_bytes ?? 0,
      };
    }
  }
  if (dirs) applyDirs(dirs);
}

function applyBundle(bundle: ProDocBundleEvent): void {
  const key = bundleKeyOf(bundle);
  const previous = prodoc.entries[key];
  prodoc.entries[key] = {
    files: bundle.files ?? {},
    skipped: bundle.skipped ?? [],
    error: null,
    docs: bundle.stats?.documents ?? Object.keys(bundle.files ?? {}).length,
    bytes: bundle.stats?.bytes ?? 0,
    truncated: !!bundle.stats?.truncated,
    loading: false,
    core: bundle.core ?? previous?.core ?? '',
  };
}

function applyError(error: { team_id?: string | null; core?: string; root: string; error: string }): void {
  const key = bundleKeyOf(error);
  const previous = prodoc.entries[key] ?? emptyEntry(error.core ?? '');
  // 失败时**清空 files**：留着上一次的内容会让人以为"目录打开了"，而实际
  // 上是旧快照——文档图的节点与磁盘对不上比空白更难排查。
  prodoc.entries[key] = { ...previous, files: {}, error: error.error, loading: false };
}

function applyDirs(dirs: ProDocDirsEvent): void {
  prodoc.browsePath = dirs.path ?? null;
  prodoc.browseEntries = dirs.entries;
  if (dirs.roots && dirs.roots.length > 0) prodoc.browseRoots = dirs.roots;
}

/**
 * 一次 `InvokeModuleOp` 失败（`ModuleInvokeResult{ok:false}`）。
 *
 * 模块业务失败多数另有 `prodoc.error` 事件（面板据此清空加载态）；这里兜的
 * 是**没有事件**的失败：模块没挂载 / 方法未声明 / 调用超时。没有这一步，界面
 * 会永远停在「正在扫描文档目录…」或「检查中…」。
 */
function applyInvokeFailure(method: string, error: string): void {
  console.warn(`[prodoc] ${method} 调用失败：`, error);
  if (method === 'RequestProDocBundle') {
    const core = state.activeRegion ?? null;
    const key = activeKey(lastContext?.teamId.value ?? null, core);
    if (!key) return;
    const previous = prodoc.entries[key] ?? emptyEntry(core ?? '');
    prodoc.entries[key] = { ...previous, files: {}, error, loading: false };
    return;
  }
  if (method === 'ProDocCheck') {
    prodoc.checking = false;
  }
}

/**
 * 拦下本模块的 `ModuleInvokeResult`：成功不处理（业务数据走模块事件），
 * 失败时复位界面。返回 false = 已消费；其它事件原样放行给壳的 reducer。
 */
function acceptEvent(event: unknown): boolean {
  const frame = event as {
    ModuleInvokeResult?: { module?: string; method?: string; ok?: boolean; error?: string };
  };
  const result = frame.ModuleInvokeResult;
  if (!result || result.module !== MODULE_ID) return true;
  if (!result.ok) applyInvokeFailure(result.method ?? '', result.error ?? '模块调用失败');
  return false;
}

registerPanelExtension(definePanelExtension({
  id: MODULE_ID,
  hooks: { setup, acceptEvent, linkAction: handleLink, resync() { resyncProdoc(); } },
  // **主区视图**，不是浮层（2026-11 用户反馈：浮层里看文档不够好用）。
  //
  // 三条理由都写进了 Panel 的 `PanelMainView` 文档：文档画布需要独占主区
  // （可平移缩放的画布塞在浮层里，边框与 padding 全是浪费）；"我在看哪个
  // 文档"属于"我在做什么"，该被顶栏选中态与 `view` 偏好记住；移动端它该和
  // 聊天/设置并列，而不是埋在一个按钮后面。
  mainViews: [{
    id: 'docs',
    label: '文档',
    hint: 'ProDoc 文档群：文档图画布 / 编辑 / 检查',
    // `file-text` 是同义里最贴的（`folder` 已被工作区用掉）。
    icon: 'file-text',
    component: ProDocPanel,
    when: ({ teamId }) => available(teamId),
  }],
}));
