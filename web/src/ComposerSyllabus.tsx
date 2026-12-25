import './composer-syllabus.css';
import { useEffect, useRef, type ReactNode } from 'react';

export type WeightMode = 'frequency' | 'equal' | 'manual';
export type ComposerSeed = {
  subject: string;
  paper: string;
  from: string;
  to: string;
  tagIds: string[];
};
export type SyllabusPoint = {
  tagId: string;
  syllabusRef: string;
  chapter: number;
  knowledgePointCn?: string;
  knowledgePointEn?: string;
  questionCount: number;
  marksTotal: number;
};
export type SyllabusTree = {
  chapters: { chapter: number; title: string; titleCn?: string }[];
  points: SyllabusPoint[];
};

function Check({
  checked,
  partial,
  onToggle,
  children,
}: {
  checked: boolean;
  partial?: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) ref.current.indeterminate = !!partial;
  }, [partial]);
  return (
    <label className="syllabus-check">
      <input ref={ref} type="checkbox" checked={checked} onChange={onToggle} />
      <span>{children}</span>
    </label>
  );
}

function byRef(a: SyllabusPoint, b: SyllabusPoint) {
  return (
    a.syllabusRef.localeCompare(b.syllabusRef, 'en', { numeric: true }) ||
    a.tagId.localeCompare(b.tagId, 'en', { numeric: true })
  );
}

export function displayShares(values: number[]) {
  const total = values.reduce((sum, value) => sum + value, 0);
  const exact = values.map((value) => (total > 0 ? value / total : 1 / values.length) * 1000);
  const chunks = exact.map(Math.floor);
  const leftovers = 1000 - chunks.reduce((sum, value) => sum + value, 0);
  const ranked = exact.map((value, index) => ({ index, fraction: value - chunks[index] }));
  ranked.sort((a, b) => b.fraction - a.fraction || a.index - b.index);
  ranked.slice(0, leftovers).forEach(({ index }) => chunks[index]++);
  return chunks.map((value) => (value / 10).toFixed(1));
}

export function ComposerSyllabus({
  tree,
  busy,
  error,
  picked,
  onPick,
  weights,
  onWeights,
  mode,
  onMode,
}: {
  tree: SyllabusTree | null;
  busy: boolean;
  error: string;
  picked: string[];
  onPick: (next: string[]) => void;
  weights: Record<string, number>;
  onWeights: (next: Record<string, number>) => void;
  mode: WeightMode;
  onMode: (mode: WeightMode) => void;
}) {
  const active = new Set(picked);
  const points = [...(tree?.points || [])].sort(byRef);
  const selected = points.filter((p) => active.has(p.tagId));
  const shares = displayShares(
    selected.map((point) =>
      mode === 'equal' ? 1 : mode === 'manual' ? (weights[point.tagId] ?? 50) : point.marksTotal,
    ),
  );
  const label = (point: SyllabusPoint) =>
    `${point.syllabusRef} ${point.knowledgePointCn || point.knowledgePointEn || point.tagId}`;
  function toggle(ids: string[]) {
    if (ids.every((id) => active.has(id))) ids.forEach((id) => active.delete(id));
    else ids.forEach((id) => active.add(id));
    onPick([...active]);
  }
  function checkGroup(ids: string[]) {
    const count = ids.filter((id) => active.has(id)).length;
    return { checked: count === ids.length, partial: count > 0 && count < ids.length };
  }
  return (
    <section className="composer-syllabus" aria-label="考纲树">
      <h3>考试范围与权重</h3>
      {busy && <p role="status">读取考纲与历史题频…</p>}
      {error && (
        <p className="warning" role="status">
          {error}
        </p>
      )}
      {!busy && tree && !points.length && <p>这个学科暂时没有可选择的考点。</p>}
      {points.length > 0 && (
        <div className="syllabus-tree">
          {[...(tree?.chapters || [])]
            .sort((a, b) => a.chapter - b.chapter)
            .map((chapter) => {
              const chapterPoints = points.filter((p) => p.chapter === chapter.chapter);
              if (!chapterPoints.length) return null;
              const ids = chapterPoints.map((p) => p.tagId);
              const groups = new Map<string, SyllabusPoint[]>();
              chapterPoints.forEach((point) => {
                const ref = point.syllabusRef.split('.').slice(0, 2).join('.');
                groups.set(ref, [...(groups.get(ref) || []), point]);
              });
              const rawTitle = chapter.titleCn || chapter.title;
              const cleanTitle =
                rawTitle
                  .replace(new RegExp(`^0*${chapter.chapter}(?:\\s*[·.\\-、]\\s*|\\s+)`), '')
                  .trim() || rawTitle;
              return (
                <details key={chapter.chapter} className="syllabus-chapter">
                  <summary>
                    {chapter.chapter} · {cleanTitle}
                  </summary>
                  <Check {...checkGroup(ids)} onToggle={() => toggle(ids)}>
                    整个章节 · {chapter.chapter}
                  </Check>
                  {[...groups].map(([ref, group]) => {
                    const groupIds = group.map((p) => p.tagId);
                    return (
                      <div key={ref} className="syllabus-section">
                        {group.length > 1 && (
                          <Check {...checkGroup(groupIds)} onToggle={() => toggle(groupIds)}>
                            小节 {ref} · 全选
                          </Check>
                        )}
                        {group.map((point) => (
                          <Check
                            key={point.tagId}
                            checked={active.has(point.tagId)}
                            onToggle={() => toggle([point.tagId])}
                          >
                            {label(point)}
                          </Check>
                        ))}
                      </div>
                    );
                  })}
                </details>
              );
            })}
        </div>
      )}
      {picked.length > 0 && (
        <div className="syllabus-weights">
          <label>
            权重配比
            <select value={mode} onChange={(e) => onMode(e.target.value as WeightMode)}>
              <option value="frequency">按历年真题考频</option>
              <option value="equal">平均分配</option>
              <option value="manual">手动滑块</option>
            </select>
          </label>
          <div className="syllabus-weights-caption">
            <span>{picked.length} 个考点 · 总计 100%</span>
            <button type="button" className="text-button" onClick={() => onPick([])}>
              清空考点
            </button>
          </div>
          <div className="syllabus-weights-rows">
            {selected.map((point, index) => (
              <div className="syllabus-weight-row" key={point.tagId}>
                <span title={label(point)}>{label(point)}</span>
                {mode === 'manual' && (
                  <input
                    type="range"
                    min={1}
                    max={100}
                    value={weights[point.tagId] ?? 50}
                    aria-label={`${label(point)} 权重`}
                    onChange={(e) =>
                      onWeights({ ...weights, [point.tagId]: Number(e.target.value) })
                    }
                  />
                )}
                <output aria-label={`${point.syllabusRef} 归一化占比`}>{shares[index]}%</output>
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
