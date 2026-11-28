//! `@echolab-auto/ui-frame` 里 `NeumorphismButton` 的测试替身。
//!
//! 它是面板的**运行时依赖**（由 import map 提供），不在本仓的 node_modules 里
//! ——扩展的构建把它 externalize，测试里则换成一个带 `<slot>` 的普通按钮。
export default {
  name: 'NeumorphismButton',
  props: {
    variant: { type: String, default: '' },
    shape: { type: String, default: '' },
    size: { type: Number, default: 0 },
    disabled: { type: Boolean, default: false },
    title: { type: String, default: '' },
  },
  template: '<button class="stub-btn" :disabled="disabled"><slot /></button>',
};
