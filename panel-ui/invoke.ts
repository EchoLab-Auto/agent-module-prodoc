//! 调 ProDoc 模块方法的入口：统一走宿主通用调用通道 `InvokeModuleOp`。
//!
//! ## 为什么不再用具名命令
//!
//! 模块 2026-12 起是**进程外**（`modules.toml` 的 `kind = "stdio"` 条目）
//! 形态：宿主协议里不再有 prodoc 的具名命令变体（进程内 `Contribution::Command`
//! 只在本进程有效）。外部模块的方法要经 `InvokeModuleOp { module, method, payload }`
//! 寻址（与 checklist 同款）——方法名与 payload 字段与原来完全一致，
//! 模块侧 `commands::handle` 一行没改。
//!
//! 业务数据仍走 `ModuleEvent`（`prodoc.bundle` 等）；`ModuleInvokeResult` 只
//! 用于失败回执——失败时由 `index.ts` 的 `acceptEvent` 收下并复位界面状态。

import { sendCommand } from '@echo-agent/panel';
import { MODULE_ID } from './prodoc';

/** 发一次模块方法调用（返回是否成功发出）。 */
export function invokeProdoc(
  method: string,
  payload: Record<string, unknown>,
  core: string | null,
): boolean {
  return sendCommand(
    { InvokeModuleOp: { module: MODULE_ID, method, payload } } as never,
    core ?? undefined,
  );
}
