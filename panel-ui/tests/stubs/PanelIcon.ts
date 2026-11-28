//! `@echo-agent/panel/components/PanelIcon` 的测试替身（只保留 props）。
export default {
  name: 'PanelIcon',
  props: { name: { type: String, default: '' }, size: { type: String, default: '' } },
  template: '<i class="stub-icon" />',
};
