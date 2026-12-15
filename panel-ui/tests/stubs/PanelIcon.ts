//! `@echo-agent/panel/components/PanelIcon` 的测试替身（只保留 props）。
export default {
  name: 'PanelIcon',
  props: { name: { type: String, default: '' }, size: { type: [String, Number], default: 'sm' } },
  template: '<i class="stub-icon" />',
};
