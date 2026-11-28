//! `@echo-agent/panel` 的测试替身。
//!
//! 真实模块一加载就牵出 socket、全局 state 与全部视图——单测不需要它们，
//! 也不该让扩展的测试依赖面板的内部实现。这里只提供扩展真正用到的几样。

import { ref } from 'vue';

export const state = {
  moduleEvents: [] as Array<{ module: string; name: string; payload?: unknown; core?: string }>,
  connected: false,
  teams: [] as Array<{ id: string; enabled_modules?: string[] }>,
  activeRegion: '',
};

export const currentTeam = () => null;
export const definePanelExtension = <T>(value: T): T => value;
export const registerPanelExtension = (): void => undefined;
export const sendCommand = (): boolean => true;
export const teamModuleEnabled = (): boolean => true;
export const ref0 = ref;
