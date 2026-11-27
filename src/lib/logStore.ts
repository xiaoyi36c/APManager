import { useSyncExternalStore } from "react";

import type { LogEntry, LogLevel } from "../types";

const MAX_LOGS = 400;

let seq = 0;
let snapshot: LogEntry[] = [];
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) {
    listener();
  }
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function getSnapshot() {
  return snapshot;
}

/** 日志只通知订阅者（日志页 / 侧栏筛选），不带动主界面重渲染 */
export function appendLogLines(lines: string[], level: LogLevel) {
  if (lines.length === 0) {
    return;
  }
  const time = new Date().toTimeString().slice(0, 8);
  const entries = lines.map((text) => ({
    id: ++seq,
    time,
    level,
    text,
  }));
  const next = [...snapshot, ...entries];
  snapshot = next.length > MAX_LOGS ? next.slice(next.length - MAX_LOGS) : next;
  emit();
}

export function clearLogStore() {
  if (snapshot.length === 0) {
    return;
  }
  snapshot = [];
  emit();
}

export function useLogs(): LogEntry[] {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
