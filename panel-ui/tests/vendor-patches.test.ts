//! vendored 产物的补丁守卫。
//!
//! `vendor/prodoc-renderer/` 与 `vendor/prodoc-core/` 是上游 `DocRenderer` 仓的
//! **构建产物**，我们直接改了其中的 dist（理由与每一处改动见
//! `vendor/patches/README.md`）。这类改动的失效方式是静默的：升级 vendor 时把
//! `dist` 整个覆盖，画布照旧能打开、行为却退回上游默认——只有用户体感不对时才
//! 发现，而那时已经不知道是哪一次升级弄丢的。
//!
//! 所以每条补丁在这里留一条文本断言：覆盖 dist 后 `npm test` 直接红。

import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const renderer = readFileSync(
  fileURLToPath(new URL('../vendor/prodoc-renderer/index.js', import.meta.url)),
  'utf8',
);
const css = readFileSync(
  fileURLToPath(new URL('../vendor/prodoc-renderer/index.css', import.meta.url)),
  'utf8',
);

describe('连线动效', () => {
  it('拖动、绘制、目标和手柄都定义了关键帧', () => {
    for (const name of ['relation-march', 'relation-draw', 'link-target-pulse', 'link-handle-pop']) {
      expect(css).toContain(`@keyframes pd-${name}{`);
    }
  });

  it('仅在减少动态效果时禁用动画，并直接显示新连线', () => {
    const [normal, reduced] = css.split('@media (prefers-reduced-motion: reduce)');
    expect(normal).not.toContain('animation:none');
    expect(reduced).toContain('animation:none');
    expect(reduced).toContain('.pd-relation--new path:not(.pd-relation-hit){stroke-dashoffset:0;stroke-dasharray:none}');
    expect(reduced).toContain('.pd-doc-box--focus');
  });
});
describe('补丁台账本身（README ↔ .patch 一一对应）', () => {
  // 这条规则是这一轮补上的：`box-title-scale` 改完只更新了 README 却没留 .patch
  // 文件，而 `group-loose` 的 .patch 在功能删除后还留着——两个方向都错，且没有
  // 任何东西会红。升级 vendor 时照着 README 重放，缺文件就漏一处；照着目录重放，
  // 多出来的那一条会把已删功能加回来。
  const dir = fileURLToPath(new URL('../vendor/patches/', import.meta.url));
  const files = readdirSync(dir)
    .filter((name) => name.endsWith('.patch'))
    .map((name) => name.replace(/\.patch$/, ''))
    .sort();
  const sections = readFileSync(`${dir}README.md`, 'utf8')
    .split('\n')
    .filter((line) => line.startsWith('## `'))
    .map((line) => line.slice(4, line.indexOf('`', 4)).replace(/\.patch$/, ''))
    .sort();

  it('每个补丁文件都有对应的说明节', () => {
    expect(files.filter((name) => !sections.includes(name))).toEqual([]);
  });

  it('每个说明节都有对应的补丁文件', () => {
    expect(sections.filter((name) => !files.includes(name))).toEqual([]);
  });
});

describe('补丁 2026-11-flow-axis（树往哪个方向长）', () => {
  it('组件接受 direction，且不带坐标的图仍按上游默认自上而下', () => {
    expect(renderer).toContain('direction: {}');
    // 判据的第一条件是「层内紧、层间松」，不足三层就退回默认，不猜。
    expect(renderer).toContain('if (boxes.length < 3) return "tb";');
    expect(renderer).toContain('if (layers.size < 2) return "tb";');
  });

  it('路由的出入边随流向换轴：lr 走右进左，tb 走出底进顶', () => {
    expect(renderer).toContain('F = e.direction === "lr"');
    expect(renderer).toContain('F ? e.from.x + e.from.w <= e.to.x || e.to.x + e.to.w <= e.from.x : e.from.y + e.from.h <= e.to.y');
    expect(renderer).toContain('i ? F ? "right" : "bottom" : t.fromSide');
  });

  it('重排按流向转置：层轴落在 x 上时，间距按真实宽高留', () => {
    expect(renderer).toContain('let lr = n.direction === "lr"');
    // 序轴按 w 排、层轴按 h 排 → 输入互换，输出再换回。
    expect(renderer).toContain('w: e.h,\n\t\t\th: e.w,');
    expect(renderer).toContain('if (lr) for (let [n, v] of ye) ye.set(n, {');
  });
});

describe('补丁 2026-11-box-title-scale（标题随卡片缩放）', () => {
  it('卡片成为容器，标题字号用容器查询单位而不是写死的绝对值', () => {
    // 三件事缺一不可：容器 → 单位有意义；clamp → 两端有界；回退值 → 旧环境不退回 15px。
    expect(css).toContain('container-type:inline-size');
    expect(css).toContain('clamp(15px,8.65cqw,20px)');
    expect(css).toContain('font-size:17px;font-size:clamp(15px,8.65cqw,20px)');
  });

  it('覆盖段真的在（不是只改了上游那一处）', () => {
    // 上游 `.pd-doc-box__title` 里的 15px 仍然存在——覆盖段必须在它之后，
    // 靠层叠赢。这条断言防的是「升级 vendor 时把补丁段一起覆盖掉」：
    // 那时剩下的是一个能打开、但字号退回 15px 的画布。
    const fallback = css.indexOf('font-size:17px;font-size:clamp(15px,8.65cqw,20px)');
    const upstream = css.indexOf('font-size:15px;font-weight:600');
    expect(upstream).toBeGreaterThan(0);
    expect(fallback).toBeGreaterThan(upstream);
  });

  it('内边距收紧，字号变大后每行不少截字', () => {
    expect(css).toContain('container-type:inline-size;padding:9px 10px');
  });
});

describe('补丁 2026-11-relayout-save（分层重排落盘）', () => {
  it('「💾 保存布局」的落盘出口还在', () => {
    // `saveRelayout` 是补丁新增的函数名，上游没有。
    expect(renderer).toContain('saveRelayout');
  });
});

describe('补丁 2026-11-pan-feel（画布平移手感）', () => {
  it('画布用受控平移（infinite），不是原生滚动', () => {
    // 关键：`infinite: ""` 在 `resolveProp = e ?? n ?? u` 里**不触发回落**，
    // 空串是 falsy → 画布退回原生 `scrollLeft` 流。原生产品的滚动带系统级
    // 阻尼/加速曲线，触屏拖动还会被 `pointerType === "touch" && !infinite`
    // 直接挡掉，体感就是「滑动太慢 / 拖不动」。
    expect(renderer).toContain('infinite: !0');
    expect(renderer).not.toContain('infinite: "",');
  });

  it('滚轮平移由画布自己派发 panBy（可调倍率），并拦下冒泡', () => {
    expect(renderer).toContain('onWheel: u[27] ||=');
    expect(renderer).toContain('c.panBy(-e.deltaX * n * 1.5, -e.deltaY * n * 1.5)');
    expect(renderer).toContain('e.preventDefault(), e.stopPropagation();');
  });

  it('Ctrl / Meta + 滚轮仍然交回 canvas 做缩放', () => {
    // 抢事件时最容易踩的一脚：把缩放也拦掉，用户就再也缩放不了。
    expect(renderer).toContain('if (e.ctrlKey || e.metaKey) return;');
  });
});
describe('补丁 2026-11-drop-group（删除 `group` 字段）', () => {
  it('渲染器不再解析 group，也不再产出分组区域或超节点', () => {
    // 删除型守卫：升级 vendor 覆盖 dist 时分组会整块复活，而画布照旧能打开
    // ——只有这里会红。行为层还有一条：`tests/renderer-smoke.test.ts` 真挂载
    // 渲染器，断言带 `group:` 的文档不产生 `.pd-doc-group`。
    expect(renderer).not.toContain('pd-doc-group');
    expect(renderer).not.toContain('pd-group-node');
    expect(renderer).not.toContain('collapsedGroups');
    expect(renderer).not.toContain('groupNodes');
    expect(renderer).not.toContain('looseGroups');
    expect(css).not.toContain('pd-doc-group');
    expect(css).not.toContain('pd-group-node');
  });

  it('prodoc-core 不再认识 group：`buildDocGraph` 不产出 groups', () => {
    const core = readFileSync(
      fileURLToPath(new URL('../vendor/prodoc-core/search-AsFgefFm.js', import.meta.url)),
      'utf8',
    );
    expect(core).not.toContain('groupNodes');
    expect(core).not.toContain('"group"');
    // 导出面也收窄了：曾经导出的 group 工具全部消失。
    expect(core).not.toMatch(/GROUP_(PAD|LABEL_H|NODE_PREFIX)/);
  });

  it('删的是分组，框 / 连线 / 层级窗口仍在', () => {
    // 反向断言：防「删多了」。这三样是图的最小骨架；层级过滤是另一项能力，
    // 误删会让顶栏下拉变成点了没反应的死控件。
    expect(renderer).toContain('pd-doc-box');
    expect(renderer).toContain('pd-relation');
    expect(renderer).toContain('maxDepth: {}');
    expect(renderer).toContain('hiddenTails(t.id) ?');
  });
});
describe('补丁 2026-11-depth-window（层级窗口）', () => {
  it('组件接受 maxDepth，且缺省（不传）时不过滤', () => {
    expect(renderer).toContain('maxDepth: {}');
    // 判定必须是「假值就放行」：面板默认不传 → 完整图，与旧行为一致。
    expect(renderer).toContain('if (!limit || !Number.isFinite(limit) || limit <= 0) return e;');
  });

  it('过滤发生在布局之前：布局真的少算节点，不是藏起来留空洞', () => {
    // 过滤时顺带统计 `hiddenTail`（被藏起来的子文档数），它必须落在**布局调用**
    // 之前——否则图按全量算过一遍再隐藏，画布上会留下空洞。
    const filter = renderer.indexOf('hiddenTail.set(');
    const layout = renderer.indexOf('Te(e.map((e) => ({');
    expect(filter).toBeGreaterThan(0);
    expect(layout).toBeGreaterThan(filter);
  });

  it('可见框上标出被藏起来的子节点数（+N）', () => {
    expect(renderer).toContain('hiddenTails(t.id) ?');
    expect(css).toContain('.pd-doc-box__tail{');
  });
});

describe('补丁 2026-11-drop-layer-band（删除层带）', () => {
  it('渲染器里不再有层带与它的点击事件', () => {
    // 删除型守卫：升级 vendor 覆盖 dist 时层带会复活，而画布照旧能打开。
    expect(renderer).not.toContain('layerBands');
    expect(renderer).not.toContain('pd-layer-band');
    expect(renderer).not.toContain('depth-pick');
    expect(css).not.toContain('pd-layer-band');
  });

  it('层带的反推依赖（布局后框的 depth 扫描）一并删掉', () => {
    // 这条 pattern 只服务于 layerBands；留着说明只删了模板、没删计算。
    expect(renderer).not.toContain('if (box.attrs && box.attrs.type === "group") continue;');
  });

  it('删的是层带，层级窗口本身仍在', () => {
    // 反向断言：防"删多了"。maxDepth 过滤与 +N 角标是层级窗口的核心，误删会
    // 让下拉变成点了没反应的死控件。
    expect(renderer).toContain('maxDepth: {}');
    expect(renderer).toContain('if (!limit || !Number.isFinite(limit) || limit <= 0) return e;');
    expect(renderer).toContain('hiddenTails(t.id) ?');
  });
});
describe('补丁 2026-11-drop-blocks（删除「分块」概念）', () => {
  it('渲染器里不再有 blocks 字段、H2 提取或分块面板', () => {
    // 这条断言是**删除型**补丁的守卫：升级 vendor 把 dist 整个覆盖回来时，
    // 分块面板会连同 H2 提取一起复活，而画布照旧能打开——只有这里会红。
    expect(renderer).not.toContain('pd-doc-blocks-pop');
    expect(renderer).not.toContain('.blocks');
    expect(renderer).not.toContain('blocks:');
  });

  it('搜索索引里不再有章节级命中', () => {
    const search = readFileSync(
      fileURLToPath(new URL('../vendor/prodoc-core/search-AsFgefFm.js', import.meta.url)),
      'utf8',
    );
    expect(search).not.toContain('lowerBlocks');
    expect(search).not.toContain('"heading"');
  });

  it('样式里不再有分块面板规则', () => {
    expect(css).not.toContain('pd-doc-blocks');
  });

  it('删掉的只是分块，框与连线的实现仍在', () => {
    // 反向断言：防止"删多了"。这两样是图的最小骨架，任何一条消失都说明补丁
    // 越界了（曾经的风险是连同 vnode 常量一起误删相邻定义）。
    expect(renderer).toContain('pd-doc-box');
    expect(renderer).toContain('pd-relation');
  });
});

describe('补丁 2026-12-drop-theme-toggle（删掉画布里的三态主题开关）', () => {
  it('图头部不再渲染 NeumorphismThemeToggle（浅/深/跟随系统 三态）', () => {
    // 面板顶栏已经有一个同样的三态主题钮（`ThemeToggleButton`，绑的是同一个
    // `useTheme()`），画布里再挂一个就是**同一个控件的第二份**：位置在文档图
    // 头部最右，看着像画布自己的开关，实际改的是全局主题。
    expect(renderer).not.toContain('NeumorphismThemeToggle');
  });

  it('删的只是那个开关，图头部本身还在', () => {
    // 反向断言，防"删多了"：把整段头部误删会让工具栏消失，而画布仍能渲染。
    expect(renderer).toContain('pd-graph-header');
    expect(renderer).toContain('pd-back-btn');
  });
});

describe('补丁 2026-12-focus-node（从聊天链接定位到某一篇）', () => {
  it('组件接受 focusPath / focusRevision，并多一个 focused 事件', () => {
    expect(renderer).toContain('focusPath: {},');
    expect(renderer).toContain('focusRevision: {}');
    expect(renderer).toContain('emits: ["navigate", "save", "focused"]');
  });

  it('定位在**全部框**里查（视口裁剪后的那批找不到屏幕外的框）', () => {
    // `K` 是全部框（叠了拖拽偏移），`st` 是视口裁剪后的子集——查错集合的表现是
    // "目标在屏幕外时点了没反应"，而屏幕内一切正常，极难复现。
    expect(renderer).toContain('let box = K.value.find((e) => e.docPath === path);');
    expect(renderer).toContain('let found = K.value.find((e) => e.docPath === path);');
  });

  it('被层级窗口藏住时临时放开（否则怎么平移都看不到）', () => {
    expect(renderer).toContain('if (hidden) focusHold.value = !0;');
    // 读焦点状态的是深度窗口本身；缺这一句补丁等于没生效。
    expect(renderer).toContain('limit = focusHold.value ? 0 : O.maxDepth');
  });

  it('居中靠增量 panBy，且排在一帧之后（fit 也在 rAF 里，早一步会被覆盖）', () => {
    expect(renderer).toContain('u(() => requestAnimationFrame(() => {');
    expect(renderer).toContain('rect.width / 2 - cx * zoom - view.panX');
    expect(renderer).toContain('rect.height / 2 - cy * zoom - view.panY');
  });

  it('找不到那篇要说出来（emit null），不能安静不动', () => {
    expect(renderer).toContain('se("focused", null);');
    expect(renderer).toContain('se("focused", path);');
  });

  it('高亮的样式与 class 都在', () => {
    expect(renderer).toContain('"pd-doc-box--focus": focusBox.value === t.docPath,');
    expect(css).toContain('.pd-doc-box--focus{');
    expect(css).toContain('@keyframes pd-focus-pulse');
  });
});

describe('补丁 2026-12-icons（emoji 换成 ui-frame 图标）', () => {
  it('从 ui-frame 引入了 NeumorphismIcon', () => {
    expect(renderer).toContain('NeumorphismIcon as NI');
  });

  it('图标 + 文字的 helper 只按名字取注册表，不自己画几何', () => {
    expect(renderer).toContain('const pdI = (name, text) => [s(NI, { name, size: 14 }), o(text)]');
  });

  it('头部按钮一个 emoji 都不剩', () => {
    // 抽出来判，避免注释里的说明文字误伤（文档段落提到 emoji 是合理的）。
    const emoji = renderer.match(/[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}\u{2B00}-\u{2BFF}]/gu);
    expect(emoji, `还剩：${(emoji ?? []).join(' ')}`).toBeNull();
  });

  it('当图标用的符号字符也没了（保留下来的只在文案里当标点）', () => {
    // ↶ ↷ ✓ ✕ ↗ 这些一旦出现在 JSX children 里就是"用字符当图标"。
    for (const ch of ['↶', '↷', '✓', '✕', '↗', '▾', '▸']) {
      expect(renderer, `还剩 ${ch}`).not.toContain(ch);
    }
  });

  it('关键按钮都指向真实语义', () => {
    for (const name of ['book', 'wrench', 'grid', 'search', 'save', 'undo', 'redo', 'check', 'eye', 'pencil', 'map', 'warning', 'external', 'close', 'pointer', 'link']) {
      expect(renderer, `缺 ${name}`).toContain(`"${name}"`);
    }
  });
});

describe('补丁 2026-12-ui-layout（画布高度与两条工具栏的对齐）', () => {
  it('画布按容器高，不按视口高（100vh 会让底部被裁）', () => {
    expect(css).toContain(
      '.pd-graph-viewer{background:var(--nm-bg-color,#e0e0e0);flex-direction:column;width:100%;height:100%',
    );
    expect(css, '100vh 在面板里会把画布撑出容器').not.toMatch(/\.pd-graph-viewer\{[^}]*height:100vh/);
  });

  it('头部内距收到 8px/4px（配合面板侧全出血，两条横线左沿才对齐）', () => {
    expect(css).toMatch(/\.pd-graph-header\{[^}]*padding:var\(--nm-spacing-sm,8px\) var\(--nm-spacing-xs,4px\)/);
  });

  it('品牌降为次级：13px / 次级色（不该比文档群名更响）', () => {
    const rule = css.match(/\.pd-graph-brand\{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toContain('font-size:13px');
    expect(rule).toContain('var(--nm-text-secondary');
    expect(rule, '品牌不该再用主色 + 粗体压过标题').not.toContain('font-weight:700');
  });

  it('动作组可换行且右对齐（窄屏不撑破）', () => {
    const rule = css.match(/\.pd-graph-actions\{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toContain('flex-wrap:wrap');
    expect(rule).toContain('justify-content:flex-end');
  });

  it('按钮与面板一致：胶囊 + 32px 高 + 柔阴影', () => {
    const rule = css.match(/\.pd-back-btn\{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toContain('height:32px');
    expect(rule).toContain('var(--nm-border-radius-full');
    expect(rule, '原来是 4px/8px 的硬阴影，与面板的玻璃质感不搭').toContain('2px 2px 5px');
  });
});

describe('补丁 2026-12-doc-scroll（正文滚动到底）', () => {
  it('滚动容器绝对填充，不依赖百分比高度链', () => {
    // `height:100%` 在嵌套 flex 里可能解析成 auto——那时容器长到内容高、
    // 被祖先 `overflow:hidden` 裁掉，表现就是"滚不到底，也没有滚动条"。
    const rule = css.match(/\.pd-doc-view\{([^}]*)\}/)?.[1] ?? '';
    expect(rule).toContain('position:absolute');
    expect(rule).toContain('inset:0');
    expect(rule, '别再用百分比高度').not.toContain('height:100%');
  });

  it('底部留出余量，最后一行不贴着容器边', () => {
    const rule = css.match(/\.pd-doc-view\{([^}]*)\}/)?.[1] ?? '';
    // 20px 20px 48px：上下 20、底部 48。
    expect(rule).toMatch(/padding:20px 20px 48px/);
  });

  it('滚轮在正文里滚到头不再传给外层（避免"滚了但页面不动"的错觉）', () => {
    expect(css.match(/\.pd-doc-view\{([^}]*)\}/)?.[1] ?? '').toContain(
      'overscroll-behavior:contain',
    );
  });

  it('侧栏目录的高度上限跟随容器，不跟随视口', () => {
    // 原来是 calc(100vh - 100px)：面板里可用高度远小于视口，目录比滚动区还高，
    // sticky 贴不住、底部被裁。
    expect(css).toContain('.pd-doc-view{container-type:size}');
    expect(css).toMatch(/\.pd-doc-view \.neumorphism-toc\{max-height:calc\(100cqh/);
    expect(css, '不该再用 100vh 算目录高度').not.toMatch(
      /\.pd-doc-view \.neumorphism-toc\{[^}]*100vh/,
    );
  });

  it('渲染器根可被 flex 收缩（min-height:0），否则撑破父容器', () => {
    expect(css).toMatch(/\.pd-graph-viewer\{[^}]*min-height:0/);
  });
});
