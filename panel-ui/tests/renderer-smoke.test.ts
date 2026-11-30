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
