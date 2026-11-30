//! 扩展自己的测试配置（2026-11）。
//!
//! 此前测试借 Panel 的 `web/` 目录跑，但 Panel 的 `vitest.config.ts` 已经改成
//! **只跑面板自己的测试**（扩展改成运行期加载后，面板不再编译扩展源码）。
//! 所以这里自带一份最小配置。
//!
//! ## 两个外部依赖的替身（`alias` 而不是只靠 `vi.mock`）
//!
//! `@echo-agent/panel*` 与 `@echolab-auto/ui-frame*` 是**面板运行时**提供的模块
//! （浏览器 import map），本仓 node_modules 里没有。`vi.mock` 只替换求值，不解决
//! **模块解析**——`import` 一样会失败（`Failed to resolve import ...`）。所以这里
//! 用 alias 把它们指向 `tests/stubs/`，测试再把行为补成需要的形状。
//!
//! 用**正则精确匹配**而不是字符串前缀：`@echo-agent/panel` 作为字符串 find 会把
//! `@echo-agent/panel/components/PanelIcon` 一起吃掉，替身就换错了。
//!
//! `vue()` 插件是必须的：`tests/panel-render.test.ts` 会真挂载 `.vue` 组件，
//! 验证「用户能不能看到并点开那个下拉」。

import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

/**
 * 替身的**绝对路径**。
 *
 * alias 的 replacement 写相对路径是错的：Vite 不按 config 文件所在目录解析，
 * 于是别名静默失效（表现仍是 `Failed to resolve import`）。
 */
const stub = (name: string): string =>
  fileURLToPath(new URL(`./tests/stubs/${name}`, import.meta.url));

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: [
      {
        find: /^@echo-agent\/panel\/components\/PanelIcon$/,
        replacement: stub('PanelIcon.ts'),
      },
      { find: /^@echo-agent\/panel$/, replacement: stub('panel.ts') },
      // vendored 渲染器（`vendor/prodoc-renderer/index.js`）自身也 import 这两组
      // ui-frame 模块：冒烟测试要真挂载它，就得给出解析目标。
      {
        find: /^@echolab-auto\/ui-frame\/doc$/,
        replacement: stub('ui-frame-doc.ts'),
      },
      { find: /^@echolab-auto\/ui-frame$/, replacement: stub('ui-frame.ts') },
      {
        find: /^@echolab-auto\/ui-frame\/dist\/style\.css$/,
        replacement: stub('ui-frame-style.css'),
      },
      {
        find: /^@echolab-auto\/ui-frame\/components\/NeumorphismButton$/,
        replacement: stub('NeumorphismButton.ts'),
      },
    ],
  },
  test: {
    include: ['tests/**/*.test.ts'],
    // 纯函数测试用 node；需要 DOM 的那个文件用 `// @vitest-environment happy-dom`
    // 单独声明（happy-dom 只被那一个文件需要，不必让全体测试都付这份开销）。
    environment: 'node',
  },
});
