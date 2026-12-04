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
  if (!r.ok) return;
  const v = await r.json();
  if (
    Array.isArray(v.subjects) &&
    v.subjects.length &&
    v.subjects.every((p: Pack) => p.id && p.nameCn && p.papers)
  ) {
    list = v.subjects;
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
