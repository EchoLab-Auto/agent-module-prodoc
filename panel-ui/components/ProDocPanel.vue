<script setup lang="ts">
//! ProDoc 文档群面板（**主区视图**，2026-11 起不再是浮层）。
//!
//! 两态：**选目录**（还没有文档根）与**看画布**（已打开）。
//!
//! ## 为什么是视图而不是浮层
//!
//! 浮层（`overlays`）适合"看一眼就关"的列表与表单。文档画布不是：它需要独占
//! 主区（可平移缩放的画布，边框和 padding 全是浪费）、"我在看哪个文档"该被
//! 顶栏选中态记住、移动端该和聊天/设置并列。这些是**视图**的特征。
//!
//! 布局责任也随之转移：浮层时代尺寸由 `SessionOverlay` 的 inset 算，现在宿主
//! 只给一个零 padding 的 flex 容器，滚动与间距全归本组件。
//!
//! ## 编辑：冲突合并交前端
//!
//! `saveHandler` 走 [`../write.ts`] 的 `saveFile`：带 `base` 提交，冲突时用
//! vendored 的 `merge3`（与 ProDoc CLI 同一份实现）自动合并后重发。
//!
//! 组件触发冲突面板（改动重叠、无法自动合并）时会调 `readDiskContent`——那是
//! 它在源码里硬编码的 `fetch('/__prodoc_api/raw')`，面板里没有这个端点，所以
//! 并排对照的"磁盘一侧"会显示为空。**这处缺口是有意留着的**：给组件加
//! `readHandler` prop 属于上游改动，不在这里悄悄改 vendored 产物（那样下次
//! 同步 dist 就丢）。缺了它不影响保存/合并，"采用我的版本"仍按 `disk=undefined`
//! 走强制覆盖。
//!
//! ## 目录选择：两种入口，**分开**摆
//!
//! 「已配置的根」与「浏览目录」是两个不同的问题（进已知的位置 / 找一个
//! 新位置），混在一屏里会让人不知道刚才那些按钮是干什么的。所以分成两段，
//! 各带一句说明。
//!
//! 根按钮是**两行**：`label` 是模块算出的不重名短名（`DocRenderer/document`），
//! `hint` 是 `~` 缩写的完整路径。本机就真实存在两个都叫 `document` 的根，
//! 只显示末段时它们一模一样。

import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import NeumorphismButton from '@echolab-auto/ui-frame/components/NeumorphismButton';
import PanelIcon from '@echo-agent/panel/components/PanelIcon';
import { DocGraphViewer } from '../vendor/prodoc-renderer/index.js';
import '../vendor/prodoc-renderer/index.css';
import { activeEntry, activeReport, activeRoot, browse, check, closeRoot, openRoot, prodoc, refresh, refreshAfterWrite, requestRoots } from '../index';
import { breadcrumbs, depthChoices, depthLabel, describeBundle, parentPath } from '../prodoc';
import { deleteFile, saveFile } from '../write';
import { linkIntentRevision, takeLinkIntent } from '../link-intent';

const props = defineProps<{
  teamId: string | null;
  sessionId?: string;
  /**
   * 当前 Core。由宿主传入而不是本组件读 `state.activeRegion`：
   * 视图在多上游聚合下要按"这一屏属于哪个 Core"取数据，宿主已经有一份
   * 确定的值，组件自己再读一次会多一个可能不同步的来源。
   */
  core?: string | null;
}>();

const core = computed(() => props.core ?? null);
const entry = computed(() => activeEntry(props.teamId, core.value));
const roots = computed(() => prodoc.roots);
const browseRoots = computed(() => (prodoc.browseRoots.length > 0 ? prodoc.browseRoots : prodoc.roots));
const crumbs = computed(() => breadcrumbs(prodoc.browsePath, browseRoots.value));
const summary = computed(() => (entry.value ? describeBundle(entry.value) : ''));
const skipQuery = ref('');
const skipLimit = ref(50);
watch(() => entry.value?.skipped, () => {
  skipQuery.value = '';
  skipLimit.value = 50;
});
watch(skipQuery, () => { skipLimit.value = 50; });
const matchingSkips = computed(() => {
  const rows = entry.value?.skipped ?? [];
  // 提前停止时，最后一条记录说明触发了哪项上限。优先显示，不修改原快照。
  const ordered = entry.value?.truncated && rows.length > 1 ? [...rows.slice(-1), ...rows.slice(0, -1)] : rows;
  const query = skipQuery.value.trim().toLowerCase();
  return query ? ordered.filter(({ path, reason }) =>
    path.toLowerCase().includes(query) || reason.toLowerCase().includes(query)) : ordered;
});
/** 当前根的显示信息（label 优先——绝对路径太长，扫读时认不出是哪个）。 */
const currentRoot = computed(() => activeRoot(core.value));
const report = computed(() => activeReport(props.teamId, core.value));
/** 检查面板是否展开（有错误时默认展开——那是用户最想看的）。 */
const reportOpen = ref(false);

/**
 * 层级窗口：只画到第 N 层（`all` = 全部）。
 *
 * 为什么需要它：分层布局把「深度」算得很准，但一个 68 篇、7 层的文档群铺开来
 * 是 8000+ px 宽——**看得出细节，看不出骨架**。收窄到前两层先给结构，需要时再
 * 往上调，是从粗到细读一张图的自然方式。
 *
 * 存在 localStorage 里而不是后端：这是每台设备各自的阅读习惯，跟着 Core 走反而怪。
 */
const DEPTH_KEY = 'prodoc.depth-mode';
const DEPTH_MODES = ['all', '2', '3', '4', '6'];

function loadDepthMode(): string {
  try {
    const raw = localStorage.getItem(DEPTH_KEY);
    return raw && DEPTH_MODES.includes(raw) ? raw : 'all';
  } catch {
    return 'all';
  }
}

const depthMode = ref(loadDepthMode());
const maxDepth = computed(() => (depthMode.value === 'all' ? null : Number(depthMode.value)));

/** 下拉是否展开（自己画的下拉，原生 <select> 见模板里的说明）。 */
const depthOpen = ref(false);
/** 下拉的档位：固定几档 + **当前值**（localStorage 里可能是旧版本留下的任意档）。 */
const depthChoiceList = computed(() => depthChoices(maxDepth.value));
/** 触发器上显示的当前档位文案。 */
const currentDepthLabel = computed(() => depthLabel(maxDepth.value));

/** 选中一档并收起。 */
function chooseDepth(value: string): void {
  depthMode.value = value;
  depthOpen.value = false;
}

/**
 * 点别处收起下拉。
 *
 * 监听 `document` 而不是给自己加 `@blur`：下拉里的选项是**兄弟节点**，不是触发器
 * 的子节点，`blur` 会在点击选项之前就触发、把列表先收掉（经典坑：选项点不到）。
 * 选项与触发器本身都 `@click.stop`，所以这条只在"点空白处"时生效。
 */
function closeDepthOnOutside(): void {
  depthOpen.value = false;
}
watch(depthOpen, (open) => {
  if (typeof document === 'undefined') return; // SSR / 单测
  if (open) document.addEventListener('click', closeDepthOnOutside);
  else document.removeEventListener('click', closeDepthOnOutside);
});
onBeforeUnmount(() => {
  if (typeof document !== 'undefined') document.removeEventListener('click', closeDepthOnOutside);
});
watch(depthMode, (next) => {
  try {
    localStorage.setItem(DEPTH_KEY, next);
  } catch {
    // 隐私模式 / 存储被禁用：不影响本次会话。
  }
});
watch(
  () => report.value?.issues?.length ?? 0,
  (count, previous) => {
    // 只在**新报告到达**时自动展开，不覆盖用户手动收起。
    if (count > (previous ?? 0) && (report.value?.stats?.errors ?? 0) > 0) {
      reportOpen.value = true;
    }
  },
);
const grouped = computed(() => {
  const issues = report.value?.issues ?? [];
  return [
    { level: 'error' as const, title: '错误', items: issues.filter((item) => item.level === 'error') },
    { level: 'warning' as const, title: '警告', items: issues.filter((item) => item.level === 'warning') },
    { level: 'info' as const, title: '提示', items: issues.filter((item) => item.level === 'info') },
  ].filter((group) => group.items.length > 0);
});

/**
 * 保存：交给 `write.ts`（其中包含与 CLI 一致的三路合并重试）。
 *
 * 这里只负责把"当前打开的根"补进目标——组件的 handler 签名只有
 * `(path, content, base)`，没有 root 概念（它以为自己在单根应用里）。
 */
async function handleSave(path: string, content: string, base?: string) {
  const root = prodoc.root;
  if (!root) return { ok: false, error: '没有打开的文档根' };
  const result = await saveFile({ teamId: props.teamId, core: core.value, root }, path, content, base);
  // 保存成功后静默重拉快照：`entries[key].files` 是画布重挂载时的数据源，
  // 不更新的话切走再回来会用旧快照重绘（像被回滚，只能刷新）。
  if (result.ok) refreshAfterWrite(props.teamId, core.value);
  return result;
}

/** 删除：同保存，不做合并（文件都删了没有可合并对象）。 */
async function handleDelete(path: string, base?: string) {
  const root = prodoc.root;
  if (!root) return { ok: false, error: '没有打开的文档根' };
  const result = await deleteFile({ teamId: props.teamId, core: core.value, root }, path, base);
  if (result.ok) refreshAfterWrite(props.teamId, core.value);
  return result;
}

function pick(root: string): void {
  openRoot(props.teamId, core.value, root);
}

function up(): void {
  browse(core.value, parentPath(prodoc.browsePath, browseRoots.value));
}

function enter(path: string): void {
  browse(core.value, path);
}

/**
 * 换目录：退到选择界面。
 *
 * 走 `closeRoot`（而不是自己写 `prodoc.root = null`）——它同时清掉 localStorage
 * 里「上次打开的根」的记忆。只清内存的话，下一次 `prodoc.roots` 事件（切视图
 * 重挂载 / 断线重连 / 手点刷新都会产生）会用那份记忆把用户弹回原目录，
 * 表现就是「点了换目录，一闪又回到刚才那个文档群」。
 */
function back(): void {
  closeRoot(props.teamId, core.value);
}

/**
 * 要聚焦的那篇文档（`null` = 不聚焦，画布保持原样）。
 *
 * 这是**一次性**状态：意图消费完就清，所以刷新页面后不会再次跳到某篇文档
 * （那属于"我上次在看什么"，不是"我刚点了什么"）。
 */
const focusPath = ref<string | null>(null);
/** 聚焦意图的版本号（传给渲染器，"同一篇再点一次"也要重新居中）。 */
const focusRevision = ref(0);
/**
 * 等根列表 / 快照就位的意图（一次只有一个）。
 *
 * 为什么需要"等"：链接带的是**根 + 路径**，而画布只在快照到了之后才知道那个
 * 根里有哪些文档。换了根就得等（`watch(entry.loading)`），否则会在旧快照上
 * 找一个属于新根的路径，必然找不到。
 */
const pendingFocus = ref<{ root: string | null; path: string } | null>(null);
/**
 * 跳转失败的一句话说明（内联提示，不是 toast）。
 *
 * 扩展的公开 SDK 里没有 toast（那是壳的呈现词汇），所以失败信息走面板自己的
 * 一行——它比 toast 好在：停留不消失，用户回头还能看见"为什么没跳过去"。
 */
const linkHint = ref<string | null>(null);

/**
 * 消费一次"从聊天链接跳进来"的意图。
 *
 * 四种落点，按顺序判断：
 * 1. 链接没带根、也没打开的根 → 用唯一的根（只有一个文档群时不值得让用户再选）；
 *    一个根都没有时给一句提示，而不是静默什么都不做；
 * 2. 已打开的就是那个根 → 直接聚焦；
 * 3. 打开的是别的根 → 换根，快照到达后聚焦；
 * 4. 都还没就位 → 挂成 pending，等快照。
 */
function consumeLinkIntent(): void {
  const target = takeLinkIntent();
  if (!target) return;
  linkHint.value = null;

  const root = target.root ?? prodoc.root ?? singleRoot();
  if (!root) {
    pendingFocus.value = target;
    linkHint.value = '还没有可用的文档群——先在下面选一个目录，再点那条链接';
    return;
  }
  if (prodoc.root !== root) {
    pendingFocus.value = target;
    openRoot(props.teamId, core.value, root);
    return;
  }
  applyFocus(target.path);
}

/** 唯一的文档群（0 个或多个时给 null：那两种情况都不该替用户猜）。 */
function singleRoot(): string | null {
  return prodoc.roots.length === 1 ? prodoc.roots[0].path : null;
}

/**
 * 把焦点落下去。**快照里没有这篇**时说清楚，而不是让画布安静地什么都不做。
 */
function applyFocus(path: string): void {
  pendingFocus.value = null;
  if (!entry.value?.files?.[path]) {
    // 清掉焦点：留着一个不存在的目标会让渲染器每次都去定位一个空框。
    focusPath.value = null;
    linkHint.value = `文档群里没有 ${path}——它可能已被移动或删除`;
    return;
  }
  linkHint.value = null;
  focusPath.value = path;
  focusRevision.value += 1;
}

onMounted(() => {
  // 一进来就拉根列表：overlay 可能是被直接点开的（没经过入口按钮的 prefetch）。
  requestRoots(core.value);
  if (!prodoc.root) browse(core.value, null);
  // 首次进入（视图是这次点链接才切过来的）：意图已经落在模块里了。
  consumeLinkIntent();
});

// 已经停在文档视图、又点了另一条链接：`setMainView` 不会重建组件，只能靠
// 版本号醒来。
watch(linkIntentRevision, () => consumeLinkIntent());

// 换根之后要等新快照——在旧快照上找新根的路径必然找不到。
watch(
  () => entry.value?.loading,
  (loading) => {
    if (loading === false && pendingFocus.value && entry.value?.files) {
      applyFocus(pendingFocus.value.path);
    }
  },
);

// 根列表晚于意图到达（冷启动直接点链接）：这时候才知道该打开哪个根。
watch(
  () => prodoc.roots.length,
  () => {
    const pending = pendingFocus.value;
    if (!pending) return;
    if (pending.root) {
      if (prodoc.root !== pending.root) return; // 已经发过 openRoot，等快照
      applyFocus(pending.path);
      return;
    }
    consumeLinkIntent();
  },
);
</script>

<template>
  <div class="prodoc-panel">
    <!-- ── 已打开：画布 ───────────────────────────────────────── -->
    <template v-if="prodoc.root && entry">
      <header class="prodoc-bar">
        <div class="prodoc-bar-main">
          <PanelIcon name="file-text" size="md" />
          <span class="prodoc-root-wrap" :title="currentRoot?.hint || prodoc.root">
            <!-- 标题与摘要同一排：摘要挂在两行块的右边会垂直居中，飘在第一行和
                 路径之间，看起来像没归位。 -->
            <span class="prodoc-root-line">
              <strong class="prodoc-root">{{ currentRoot?.label ?? prodoc.root }}</strong>
              <span class="prodoc-summary">{{ summary }}</span>
            </span>
            <span v-if="currentRoot?.hint && currentRoot.hint !== currentRoot.label" class="prodoc-root-hint">
              {{ currentRoot.hint }}
            </span>
          </span>
        </div>
        <div class="prodoc-bar-actions">
          <!-- 层级：**自己画的下拉**，不用原生 <select>。
               原生 select 的三个坑：`appearance:none` 去掉箭头后看起来像纯文字（用户
               以为没渲染）；弹出层是浏览器原生绘制的，颜色跟随系统而不受这里控制，
               深色主题下选项与背景同色 = 一张空白列表；`option` 无法带图标/字数。
               自己画一个按钮 + 列表，样式与行为都在本组件里，上面三条一次性消掉。 -->
          <div class="prodoc-depth">
            <button
              type="button"
              class="prodoc-depth-trigger"
              title="只画到第 N 层：大图先看骨架，需要时再逐层展开"
              aria-haspopup="listbox"
              :aria-expanded="depthOpen"
              @click.stop="depthOpen = !depthOpen"
            >
              <span class="prodoc-depth-label">层级</span>
              <span class="prodoc-depth-value">{{ currentDepthLabel }}</span>
              <!-- 折叠指示走注册表语义（原来是字符 ▾：字形宽度与基线跟着字体走）。 -->
              <PanelIcon class="prodoc-depth-caret" name="chevron-down" :size="12" />
            </button>
            <ul v-if="depthOpen" class="prodoc-depth-menu" role="listbox" aria-label="层级">
              <li
                v-for="opt in depthChoiceList"
                :key="opt.value"
                role="option"
                :aria-selected="opt.value === depthMode"
                :class="['prodoc-depth-item', { 'is-active': opt.value === depthMode }]"
              >
                <button type="button" @click.stop="chooseDepth(opt.value)">{{ opt.label }}</button>
              </li>
            </ul>
          </div>
          <NeumorphismButton
            variant="glass"
            shape="pill"
            :size="32"
            :disabled="prodoc.checking"
            title="检查文档图：断链 / 重复 id / 环 / 孤立…"
            @click="check(teamId, core)"
          >
            {{ prodoc.checking ? '检查中…' : '检查' }}
          </NeumorphismButton>
          <NeumorphismButton variant="glass" shape="pill" :size="32" @click="refresh(teamId, core)">
            刷新
          </NeumorphismButton>
          <NeumorphismButton variant="glass" shape="pill" :size="32" @click="back">
            换目录
          </NeumorphismButton>
        </div>
      </header>

      <!-- 错误条：比空白画布有用得多 -->
      <div v-if="entry.error" class="prodoc-error">
        <PanelIcon name="circle-info" size="sm" />
        <span>{{ entry.error }}</span>
      </div>

      <details v-if="entry.skipped.length || entry.truncated" class="prodoc-skipped">
        <summary>
          {{ entry.truncated ? '扫描提前停止，未载入总数未知' : '扫描不完整' }} · {{ entry.skipped.length }} 条跳过记录
        </summary>
        <div v-if="entry.skipped.length">
          <input v-model="skipQuery" type="search" aria-label="筛选跳过记录"
            placeholder="按路径或原因筛选" @keydown.esc.stop="skipQuery = ''" />
          <span role="status">{{ matchingSkips.length ? `匹配 ${matchingSkips.length} 条` : '没有匹配记录' }}</span>
          <ul v-if="matchingSkips.length">
            <li v-for="(item, index) in matchingSkips.slice(0, skipLimit)" :key="index">
              <code>{{ item.path }}</code> — {{ item.reason }}
            </li>
            <li v-if="matchingSkips.length > skipLimit">
              <button type="button" @click="skipLimit += 50">显示更多（剩余 {{ matchingSkips.length - skipLimit }} 条）</button>
            </li>
          </ul>
        </div>
      </details>

      <!-- 检查结果：有错误时默认展开，纯警告时收起（草稿是常态，不该挡画布） -->
      <section v-if="report" class="prodoc-report">
        <button class="prodoc-report-head" @click="reportOpen = !reportOpen">
          <PanelIcon :name="report.stats?.errors ? 'circle-close' : 'circle-info'" size="sm" />
          <span>
            检查：{{ report.stats?.documents ?? 0 }} 篇 ·
            {{ report.stats?.errors ?? 0 }} 个错误 / {{ report.stats?.warnings ?? 0 }} 条警告
          </span>
          <span class="prodoc-report-toggle">{{ reportOpen ? '收起' : '展开' }}</span>
        </button>
        <div v-if="reportOpen" class="prodoc-report-body">
          <p v-if="grouped.length === 0" class="prodoc-empty">没有发现问题。</p>
          <template v-for="group in grouped" :key="group.level">
            <h4 :class="['prodoc-report-level', `is-${group.level}`]">{{ group.title }}</h4>
            <ul>
              <li v-for="(issue, index) in group.items" :key="`${issue.rule}-${index}`">
                <code>{{ issue.rule }}</code>
                <span>{{ issue.message }}</span>
                <em v-if="issue.file">{{ issue.file }}</em>
              </li>
            </ul>
          </template>
        </div>
      </section>

      <div v-if="linkHint" class="prodoc-link-hint">
        <PanelIcon name="circle-info" size="sm" />
        <span>{{ linkHint }}</span>
      </div>

      <div v-if="entry.loading" class="prodoc-loading">
        <PanelIcon name="circle-info" size="sm" />
        <span>正在扫描文档目录…</span>
      </div>

      <div v-else-if="!entry.error" class="prodoc-canvas">
        <!-- `:key` 按「core + 根」重建实例：渲染器内部有一份**按相对路径**
             存的编辑缓存（`{...files, ...本地编辑}`），换根不重建的话，新根的
             `index.md` 会被旧根同名文件的编辑内容覆盖——画布上出现的是上一个
             目录的文字。 -->
        <DocGraphViewer
            :key="JSON.stringify([teamId, core, prodoc.root])"
            :canvas-scope="JSON.stringify([teamId, core, prodoc.root])"
          :files="entry.files"
          :max-depth="maxDepth"
          :save-handler="handleSave"
          :delete-handler="handleDelete"
          :focus-path="focusPath"
          :focus-revision="focusRevision"
          @focused="(path: string | null) => { if (path) linkHint = null }"
        />
      </div>
    </template>

    <template v-else>
      <section class="prodoc-picker">
        <!-- ① 发现的文档群：自动识别结果（模块在发现范围里找带 `prodoc: true` 的目录） -->
        <div class="prodoc-section">
          <h3 class="prodoc-section-title">
            发现的文档群
            <span class="prodoc-section-note">
              目录里有文档声明了 <code>prodoc: true</code>
            </span>
          </h3>
          <ul class="prodoc-root-list">
            <li v-for="root in roots" :key="root.path">
              <button class="prodoc-root-item" :title="root.hint || root.path" @click="pick(root.path)">
                <PanelIcon name="file-text" size="sm" />
                <span class="prodoc-root-item-text">
                  <span class="prodoc-root-item-label">{{ root.label }}</span>
                  <span v-if="root.hint && root.hint !== root.label" class="prodoc-root-item-hint">
                    {{ root.hint }}
                  </span>
                </span>
              </button>
            </li>
          </ul>
          <p v-if="roots.length === 0" class="prodoc-empty">
            没有发现文档群。在文档的参数区（文件最前面的 <code>---</code> 块）里加一行
            <code>prodoc: true</code>，ProDoc 就会自动把它收进来；发现范围由
            <code>modules.toml</code> 的 <code>[module.config] roots</code> 决定。
          </p>
          <p class="prodoc-hint">
            上限：{{ prodoc.caps.max_files || '—' }} 篇 /
            单文件 {{ Math.round((prodoc.caps.max_file_bytes || 0) / 1024) || '—' }} KB。
          </p>
        </div>

        <!-- ② 浏览目录：找一个新位置 -->
        <div class="prodoc-section">
          <h3 class="prodoc-section-title">
            浏览目录
            <span class="prodoc-section-note">只能进到已配置的根之内</span>
          </h3>
          <div class="prodoc-crumbs">
            <button class="prodoc-crumb" @click="browse(core, null)">根列表</button>
            <template v-for="crumb in crumbs" :key="crumb.path">
              <span class="prodoc-sep">/</span>
              <button class="prodoc-crumb" @click="enter(crumb.path)">{{ crumb.label }}</button>
            </template>
            <NeumorphismButton
              v-if="prodoc.browsePath"
              variant="glass"
              shape="pill"
              :size="32"
              @click="up"
            >
              上一级
            </NeumorphismButton>
            <NeumorphismButton
              v-if="prodoc.browsePath"
              variant="glass"
              shape="pill"
              :size="32"
              @click="pick(prodoc.browsePath as string)"
            >
              用这个目录
            </NeumorphismButton>
          </div>

          <ul class="prodoc-dirs">
            <li v-for="dir in prodoc.browseEntries" :key="dir.path">
              <button class="prodoc-dir" @click="enter(dir.path)">
                <PanelIcon name="folder" size="sm" />
                <span class="prodoc-dir-name">{{ dir.name }}</span>
              </button>
            </li>
            <li v-if="prodoc.browseEntries.length === 0" class="prodoc-empty">
              {{ prodoc.browsePath ? '这一层没有子目录' : '从上面的根选一个，或告诉我你想加哪个目录' }}
            </li>
          </ul>
        </div>
      </section>
    </template>
  </div>
</template>

<style scoped>
.prodoc-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  /* 主区视图：宿主容器已是 flex column + overflow hidden，这里只声明
     "占满并让内部滚动"，不重复设 100%（父级高度由 `.extension-view` 定）。 */
  flex: 1 1 auto;
  min-height: 0;
  min-width: 0;
  padding: 12px;
  box-sizing: border-box;
}

.prodoc-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nm-spacing-12);
  flex-wrap: wrap;
}

.prodoc-bar-main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.prodoc-root-wrap {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
  line-height: 1.35;
}

.prodoc-root-line {
  display: flex;
  align-items: center;
  gap: var(--nm-spacing-sm);
  min-width: 0;
}

/* 层级：文档群名是这一屏的**身份**，该比下面的品牌更响。
   （品牌在渲染器头部，已被压到 13px 次级色——上一版它 17px 粗体，压在
   13px 的文档群名上面，读起来像"ProDoc"才是标题。） */
.prodoc-root {
  font-size: 14px;
  font-weight: 600;
  color: var(--nm-text-primary);
}

.prodoc-root-hint {
  font-family: var(--nm-font-mono, monospace);
  font-size: 11px;
  opacity: 0.58;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 52ch;
}

/* 摘要做成静默的小徽标：它是有用的量（几篇 / 多大），但不该与文档群名抢行。 */
.prodoc-summary {
  flex: 0 0 auto;
  padding: 0 var(--nm-spacing-6);
  height: 20px;
  line-height: 20px;
  border-radius: var(--nm-border-radius-full);
  background: color-mix(in srgb, var(--nm-text-secondary) 10%, transparent);
  color: var(--nm-text-secondary);
  font-size: var(--nm-font-sm);
  white-space: nowrap;
}

.prodoc-bar-actions {
  display: flex;
  align-items: center;
  gap: var(--nm-spacing-sm);
  /* 换行时右对齐：否则动作组掉到下一行会从左沿开始，与上面的标题形成
     一条参差的错位（窄屏常见）。 */
  margin-left: auto;
}

/* 层级下拉：与胶囊按钮同高；弹出层显式给定前景/背景色 ——
   颜色绝不靠继承（原生 select 的弹出层就是栽在这上面：深色主题下选项与背景同色，
   列表看起来是空的）。 */
.prodoc-depth {
  position: relative;
  display: inline-flex;
  flex: 0 0 auto;
}

.prodoc-depth-trigger {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 32px;
  padding: 0 10px 0 12px;
  border: none;
  border-radius: 999px;
  background: transparent;
  font: inherit;
  font-size: 12px;
  color: var(--nm-text-secondary, #666);
  cursor: pointer;
  white-space: nowrap;
  box-shadow: inset 2px 2px 4px var(--nm-shadow-dark, rgba(0, 0, 0, 0.12)),
    inset -2px -2px 4px var(--nm-shadow-light, rgba(255, 255, 255, 0.7));
}

.prodoc-depth-trigger:hover {
  color: var(--nm-text-primary, #333);
}

.prodoc-depth-label {
  opacity: 0.7;
}

.prodoc-depth-value {
  font-weight: 600;
}

/* 尺寸由 `:size` 给（12 档）；这里只管不收缩与旋转动画。 */
.prodoc-depth-caret {
  flex: 0 0 auto;
  opacity: 0.7;
  transition: transform var(--nm-transition-fast);
}

.prodoc-depth-trigger[aria-expanded='true'] .prodoc-depth-caret {
  transform: rotate(180deg);
}

.prodoc-depth-menu {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  z-index: 30;
  min-width: 132px;
  margin: 0;
  padding: 6px;
  list-style: none;
  border-radius: 12px;
  /* 显式给底色与前色，见上面的注释 */
  background: var(--nm-surface-color, var(--nm-bg-color, #e0e0e0));
  color: var(--nm-text-primary, #333);
  border: 1px solid var(--nm-border-subtle, rgba(0, 0, 0, 0.08));
  box-shadow: 6px 6px 14px var(--nm-shadow-dark, rgba(0, 0, 0, 0.16)),
    -6px -6px 14px var(--nm-shadow-light, rgba(255, 255, 255, 0.8));
}

.prodoc-depth-item button {
  display: block;
  width: 100%;
  padding: 7px 10px;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: inherit;
  font: inherit;
  font-size: 12px;
  text-align: left;
  cursor: pointer;
}

.prodoc-depth-item button:hover {
  background: var(--nm-surface-raised, rgba(0, 0, 0, 0.06));
}

.prodoc-depth-item.is-active button {
  color: var(--nm-primary-color, #cdfa4e);
  font-weight: 600;
  background: color-mix(in srgb, var(--nm-primary-color, #cdfa4e) 16%, transparent);
}

.prodoc-error {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: 10px;
  background: var(--echo-color-danger-soft, rgba(200, 60, 60, 0.12));
  color: var(--echo-color-danger, #b23);
  font-size: 13px;
}

.prodoc-skipped {
  font-size: 12px;
  border-inline-start: 3px solid #c58b32;
  padding: 5px 10px;
  background: rgba(197, 139, 50, 0.08);
  overflow-wrap: anywhere;
}
.prodoc-skipped summary { cursor: pointer; font-weight: 600; }
.prodoc-skipped input {
  color: inherit;
  background: transparent;
  border: 1px solid currentColor;
  border-radius: 6px;
  padding: 4px 8px;
  margin: 6px 8px 0 0;
  width: min(20em, 100%);
  box-sizing: border-box;
}
.prodoc-skipped li { padding-block: 3px; }

.prodoc-skipped ul {
  margin: 4px 0 0;
  padding-left: 18px;
  max-height: 120px;
  overflow: auto;
}

.prodoc-report {
  border-radius: 10px;
  background: var(--echo-color-surface-raised, rgba(0, 0, 0, 0.04));
  font-size: 12px;
}

.prodoc-report-head {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  border: none;
  background: none;
  padding: 8px 10px;
  cursor: pointer;
  color: inherit;
  font: inherit;
  text-align: left;
}

.prodoc-report-toggle {
  margin-left: auto;
  opacity: 0.6;
}

.prodoc-report-body {
  padding: 0 10px 10px;
  max-height: 220px;
  overflow: auto;
}

.prodoc-report-body ul {
  margin: 2px 0 6px;
  padding-left: 16px;
}

.prodoc-report-body li {
  display: flex;
  gap: 6px;
  align-items: baseline;
  flex-wrap: wrap;
  line-height: 1.7;
}

.prodoc-report-body em {
  opacity: 0.62;
  font-style: normal;
  font-family: var(--echo-font-mono, monospace);
}

.prodoc-report-level {
  margin: 6px 0 0;
  font-size: 12px;
  font-weight: 600;
}

.prodoc-report-level.is-error {
  color: var(--echo-color-danger, #b23);
}

/* 值全部走令牌（ui-frame `design-philosophy.md` §七：一切间距来自可枚举刻度）。
   相邻的 `.prodoc-loading` 一类仍是字面量——那是迁出前就有的存量，改它要重测
   整块布局；新写的样式不再添新的。 */
.prodoc-link-hint {
  display: flex;
  align-items: center;
  gap: var(--nm-spacing-6);
  margin: 0 var(--nm-spacing-12) var(--nm-spacing-sm);
  padding: var(--nm-spacing-6) var(--nm-spacing-10);
  border-radius: var(--nm-border-radius-sm);
  font-size: var(--nm-font-sm);
  color: var(--nm-text-secondary);
  /* 警告底色：用库里的 warning 色，不再带一个自造的回退值（回退色会和主题脱节）。 */
  background: color-mix(in srgb, var(--nm-color-warning) 12%, transparent);
}

.prodoc-loading {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  opacity: 0.8;
}

.prodoc-canvas {
  flex: 1;
  min-height: 0;
  /* 画布要明确的可用高度，否则 auto 布局会塌成 0。 */
  position: relative;
  /* 双保险：渲染器根节点写的是 `height:100%`（百分比），这里再用 flex 让它
     拉伸——百分比在少数嵌套场景下会解析成 auto，那时它会长到内容高、被外层
     裁掉，表现就是"滚不到底"。flex 拉伸不依赖百分比。 */
  display: flex;
  flex-direction: column;
  overflow: hidden;
  /* **全出血**：抵消 `.prodoc-panel` 的 12px 内距。
     为什么值得这么做——画布区域白得 24px 宽；更实际的是对齐：渲染器头部
     自己有 12px 内距，若画布再被父级缩进 12px，两条工具栏的左沿就差 12px
     （上一版实测就是这样，"source/document" 与 "ProDoc" 没对齐）。 */
  margin: 0 calc(-1 * var(--nm-spacing-12)) calc(-1 * var(--nm-spacing-12));
}

.prodoc-picker {
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: auto;
}

.prodoc-hint {
  margin: 0;
  font-size: 12px;
  opacity: 0.72;
  line-height: 1.6;
}

.prodoc-section {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.prodoc-section-title {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin: 0;
  font-size: 13px;
  font-weight: 600;
}

.prodoc-section-note {
  font-size: 11px;
  font-weight: 400;
  opacity: 0.58;
}

.prodoc-root-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.prodoc-root-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  border: none;
  background: none;
  padding: 6px 8px;
  border-radius: 8px;
  cursor: pointer;
  color: inherit;
  font: inherit;
  text-align: left;
}

.prodoc-root-item:hover {
  background: var(--echo-color-surface-raised, rgba(0, 0, 0, 0.05));
}

.prodoc-root-item-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.35;
}

.prodoc-root-item-label {
  font-size: 13px;
}

.prodoc-root-item-hint {
  font-family: var(--echo-font-mono, monospace);
  font-size: 11px;
  opacity: 0.58;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 60ch;
}

.prodoc-crumbs {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
  font-size: 12px;
}

.prodoc-crumb {
  border: none;
  background: none;
  padding: 2px 4px;
  cursor: pointer;
  color: inherit;
  font: inherit;
  text-decoration: underline dotted;
}

.prodoc-sep {
  opacity: 0.5;
}

.prodoc-dirs {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.prodoc-dir {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  border: none;
  background: none;
  padding: 6px 8px;
  border-radius: 8px;
  cursor: pointer;
  color: inherit;
  font: inherit;
  text-align: left;
}

.prodoc-dir:hover {
  background: var(--echo-color-surface-raised, rgba(0, 0, 0, 0.05));
}

.prodoc-dir-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.prodoc-empty {
  font-size: 12px;
  opacity: 0.6;
}
</style>
