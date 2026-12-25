/// <reference types="vite/client" />
import { useSyncExternalStore } from 'react';
export type PaperRule = {
  label: string;
  durationMinutes: number;
  targetMarks: number;
  components: string[];
  formatType: string;
};
export type Pack = {
  id: string;
  nameCn: string;
  name: string;
  default?: boolean;
  version?: number;
  filenameRegex?: string;
  papers: Record<string, PaperRule>;
};
const packaged = import.meta.glob<Pack>('../../server/assets/packs/*/manifest.json', {
  eager: true,
  import: 'default',
});
let list = Object.values(packaged);
const listeners = new Set<() => void>();
export function defaultSubject() {
  return list.find((s) => s.default)?.id || list[0]?.id || '';
}
export const subjectName = (s: string) => list.find((p) => p.id === s)?.nameCn || s;
export const packFor = (s: string) => list.find((p) => p.id === s);
export async function refreshPacks() {
  const r = await fetch('/api/subjects');
  if (!r.ok) {
    let message = '';
    try {
      const text = await r.text();
      try {
        const detail = JSON.parse(text) as { error?: unknown };
        if (typeof detail.error === 'string') message = detail.error;
      } catch {
        message = text.trim();
      }
    } catch {}
    throw new Error(message.slice(0, 200) || `服务器返回状态 ${r.status}`);
  }
  let v: unknown;
  try {
    v = await r.json();
  } catch {
    throw new Error('学科目录响应格式无效，已回退到内置目录');
  }
  const subjects = v && typeof v === 'object' ? (v as { subjects?: unknown }).subjects : undefined;
  if (!Array.isArray(subjects)) {
    throw new Error('学科目录数据格式异常，已回退到内置目录');
  }
  if (
    subjects.length &&
    subjects.every((p: Pack) => p && typeof p.id === 'string' && p.id && p.nameCn && p.papers)
  ) {
    list = subjects as Pack[];
    listeners.forEach((f) => f());
  }
}
export function usePacks() {
  return useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => {
        listeners.delete(cb);
      };
    },
    () => list,
  );
}
