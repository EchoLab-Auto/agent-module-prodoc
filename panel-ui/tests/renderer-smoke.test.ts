//! 渲染器冒烟测试：**真挂载** vendored 渲染器，验证图能画出来。
//!
//! ## 为什么需要它
//!
//! 本仓对 `vendor/prodoc-renderer/index.js` 做的是**删除型**手术（删分块、删层带、
//! 删分组）。这类改动的坏味道是「语法通过、构建通过、一打开就白屏」：删掉一个
//! 单字母符号的定义，只要还有一处引用，运行时就是 `ReferenceError`。`vite build`
//! 看不见（JS 未定义变量不是编译错误），纯函数测试也看不见。
//!
//! 所以这里用 happy-dom + 原生 `createApp` 把渲染器**真挂载**一次，断言画布上
//! 出现预期数量的框。只要渲染过程抛错，挂载就失败。
//!
//! 不用 `@vue/test-utils`：它的 stub 注册表要求每个「组件名」都能当 WeakMap 的键，
//! 而渲染器模板里有 `resolveDynamicComponent(...)` 分支（自定义节点类型），
//! 在没有该分支数据时会喂进非组件值、把 test-utils 自己搞崩。原生 `createApp`
//! 没有这层包装，更接近面板里的真实加载方式。
//!
//! @vitest-environment happy-dom

import { createApp } from 'vue';
import { afterEach, describe, expect, it } from 'vitest';
// 渲染器 bundle **没有 default export**，必须具名导入（面板里也是这么用的）。
import { DocGraphViewer } from '../vendor/prodoc-renderer/index.js';

/** 三个文档：a → b → c，其中两个属于同一个 `group`。 */
const FILES = {
  'a.md': '---\nid: a\ntitle: A\ngroup: G\nlink: [b]\n---\n# A\n',
  'b.md': '---\nid: b\ntitle: B\ngroup: G\nlink: [c]\n---\n# B\n',
  'c.md': '---\nid: c\ntitle: C\n---\n# C\n',
};

let mounted: { unmount: () => void } | null = null;

// ── 图标（补丁 2026-12-icons）─────────────────────────────────────────
// 头部按钮原先是一串 emoji（📚 / 🔍 / ✏️ / 💾 / 🗺 …）。它们不属于任何一套
// 图标几何：字形宽度、基线、粗细都跟着字体走，各平台渲染出来也不一样。
// 现在全部换成 ui-frame 注册表的 `NeumorphismIcon`。
//
// 这条断言守两件事：**emoji 没回来**，以及**图标真的渲染成了 svg**（只把字符
// 删掉、忘了插组件，看起来也会"没有 emoji"，但按钮会变成空白）。
describe('图标全部来自 ui-frame（补丁 2026-12-icons）', () => {
  it('头部按钮渲染成 svg 图标，且不含 emoji / 符号字符', () => {
    mountViewer();
    const host = document.body.lastElementChild as HTMLElement;
    const header = host.querySelector('header');
    expect(header, '渲染器应有头部').not.toBeNull();

    // ① 没有 emoji、也没有当图标用的符号字符（▾ ▸ ✓ ✕ ↶ ↷ ↗ …）。
    const text = header!.textContent ?? '';
    expect(text).not.toMatch(/[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}\u{2B00}-\u{2BFF}]/u);
    expect(text).not.toMatch(/[\u2190-\u21FF\u25A0-\u25FF]/);

    // ② 图标是 svg（`NeumorphismIcon` 的载体），不是一段文字。
    expect(header!.querySelectorAll('svg.nm-icon, svg').length).toBeGreaterThan(2);
  });
});

function mountViewer(): HTMLElement {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const app = createApp(DocGraphViewer, {
    files: FILES,
    saveHandler: () => {},
    deleteHandler: () => {},
  });
  app.mount(host);
  mounted = app;
  return host;
}

afterEach(() => {
  mounted?.unmount();
  mounted = null;
  document.body.innerHTML = '';
});

describe('渲染器冒烟（vendored dist 真挂载）', () => {
  it('整批拖动只产生一次撤销', async () => {
    const host = mountViewer();
    const boxes = () => Array.from(host.querySelectorAll<HTMLElement>('.pd-doc-box'), el => parseFloat(el.style.left));
    const initial = boxes();
    Array.from(host.querySelectorAll('button')).find(b => b.textContent?.includes('编辑图'))!.click();
    await Promise.resolve();
    host.querySelector<HTMLButtonElement>('.marks .tools button')!.click();
    await Promise.resolve();
    const drag = async (x:number, y:number, endX:number, endY:number) => {
      host.querySelector('.marks .surface')!.dispatchEvent(new PointerEvent('pointerdown',{button:0,clientX:x,clientY:y,pointerId:1}));
      host.querySelector('.marks')!.dispatchEvent(new PointerEvent('pointerup',{clientX:endX,clientY:endY,pointerId:1}));
      await Promise.resolve();
    };
    await drag(-5000,-5000,5000,5000);
    const y = parseFloat(host.querySelector<HTMLElement>('.pd-doc-box')!.style.top)+5;
    await drag(initial[0]+5,y,initial[0]+25,y);
    expect(boxes()).toEqual(initial.map(x=>x+20));
    host.querySelector<HTMLButtonElement>('[aria-label="撤销"]')!.click();
    await Promise.resolve();
    expect(boxes()).toEqual(initial);
  });
  it('小地图默认收起，展开后显示全部节点', async () => {
    const host = mountViewer();
    const toggle = host.querySelector<HTMLButtonElement>('.pd-map button')!;
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    toggle.click();
    await Promise.resolve();
    expect(host.querySelectorAll('.pd-map rect')).toHaveLength(3);
    toggle.click();
    await Promise.resolve();
    expect(host.querySelector('.pd-map svg')).toBeNull();
  });
  it('画布渲染出全部框', () => {
    const host = mountViewer();
    expect(host.querySelectorAll('.pd-doc-box').length).toBe(3);
  });

  it('`group: G` 不再产生分组区域或超节点', () => {
    // 字段已删除：这个断言同时是行为层的守卫——解析器若被上游升级覆盖回来，
    // 这里会红，而画布本身照旧能打开（所以必须有这条）。
    const host = mountViewer();
    expect(host.querySelector('.pd-doc-group')).toBeNull();
    expect(host.querySelector('.pd-group-node')).toBeNull();
  });

  it('连线照样连（分组字段的消失不影响关系解析）', () => {
    const host = mountViewer();
    expect(host.querySelector('.pd-relation-layer')).not.toBeNull();
  });

  it('框上标着文档标题', () => {
    const host = mountViewer();
    const titles = [...host.querySelectorAll('.pd-doc-box__title')].map((n) => n.textContent);
    expect(titles.sort()).toEqual(['A', 'B', 'C']);
  });
});
