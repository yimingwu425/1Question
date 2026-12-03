import { useEffect, useId, useRef, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  ChevronDown,
  ChevronUp,
  LockOpen,
  X,
} from 'lucide-react';
import { request, type Question } from './api';
import { QuestionPreview } from './QuestionPreview';
import type { Replacement } from './ReplacementDrawer';
import './composition-questions.css';

type PreviewQuestion = { id: string; questionRef: string };
export type CompositionQuestion = Replacement & {
  key?: string;
  members: number;
  locked?: boolean;
  section?: string;
  previewQuestions?: PreviewQuestion[];
  replacementCandidates?: Replacement[];
};
export type CompositionEdit =
  | { action: 'move'; delta: -1 | 1 }
  | { action: 'replace'; replacementId: string }
  | { action: 'remove' | 'unlock' | 'unlock_remove' };

function InlinePreview({ sources, active }: { sources: PreviewQuestion[]; active: boolean }) {
  const [selectedId, setSelectedId] = useState(sources[0]?.id);
  const id = sources.find((source) => source.id === selectedId)?.id || sources[0]?.id;
  const cache = useRef(new Map<string, Question>());
  const [question, setQuestion] = useState<Question>();
  const [error, setError] = useState<{ id: string; message: string }>();
  const [attempt, retry] = useState(0);

  useEffect(() => {
    if (!active || !id) return;
    const existing = cache.current.get(id);
    if (existing) {
      setQuestion(existing);
      return;
    }
    const abort = new AbortController();
    setError(undefined);
    request<Question>('/api/questions/' + encodeURIComponent(id), { signal: abort.signal })
      .then((item) => {
        if (abort.signal.aborted) return;
        if (item.id !== id) throw new Error('题目来源不匹配，请重试。');
        cache.current.set(id, item);
        setQuestion(item);
      })
      .catch((e: unknown) => {
        if (!abort.signal.aborted) {
          setError({ id, message: e instanceof Error ? e.message : '原卷读取失败。' });
        }
      });
    return () => abort.abort();
  }, [active, id, attempt]);

  if (!active || !id) return null;
  return (
    <>
      {sources.length > 1 && (
        <label className="compose-preview-source">
          预览题组小题
          <select value={id} onChange={(event) => setSelectedId(event.target.value)}>
            {sources.map((source) => (
              <option key={source.id} value={source.id}>
                Q{source.questionRef}
              </option>
            ))}
          </select>
        </label>
      )}
      {question?.id === id ? (
        <div className="compose-row-previews">
          <section aria-label="题目原卷">
            <h4>原题 (QP)</h4>
            <QuestionPreview question={question} mode="qp" />
          </section>
          <section aria-label="题目评分标准">
            <h4>评分标准 (MS)</h4>
            <QuestionPreview question={question} mode="ms" />
          </section>
        </div>
      ) : error?.id === id ? (
        <div role="alert" className="compose-preview-error">
          <span>{error.message}</span>
          <button type="button" className="text-button" onClick={() => retry((n) => n + 1)}>
            重试预览
          </button>
        </div>
      ) : (
        <p role="status">正在读取 QP / MS 预览…</p>
      )}
    </>
  );
}

function QuestionRow({
  item,
  index,
  canMoveUp,
  canMoveDown,
  canRemove,
  busy,
  onEdit,
  onReplace,
  onOpen,
}: {
  item: CompositionQuestion;
  index: number;
  canMoveUp: boolean;
  canMoveDown: boolean;
  canRemove: boolean;
  busy: boolean;
  onEdit: (action: CompositionEdit) => void;
  onReplace: () => void;
  onOpen: (id: string) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const previewId = useId();
  const position = index + 1;
  const label = `${item.paperId} ${item.questionRef}`;
  const sources = item.previewQuestions?.length
    ? item.previewQuestions
    : item.id
      ? [{ id: item.id, questionRef: item.questionRef }]
      : [];

  return (
    <article className="compose-question-row">
      <div className="compose-row-content">
        <span className="compose-index">{String(position).padStart(2, '0')}</span>
        <div className="compose-row-title">
          <h3>
            {item.paperId} · {item.questionRef}
          </h3>
          <p>{item.topic || '未标考纲'}</p>
          <small>
            {item.marks} 分{item.members > 1 ? ` · ${item.members} 个小题` : ''}
            {item.locked ? ' · 必考锁定' : ''}
          </small>
        </div>
        <div className="composition-edit compose-row-tools">
          {!!sources.length && (
            <button
              type="button"
              className="text-button compose-preview-toggle"
              aria-expanded={expanded}
              aria-controls={previewId}
              aria-label={`${expanded ? '收起' : '展开'}第 ${position} 题 QP/MS 预览`}
              onClick={() => setExpanded((value) => !value)}
            >
              {expanded ? <ChevronUp size={15} /> : <ChevronDown size={15} />}
              QP/MS 预览
            </button>
          )}
          <button
            type="button"
            className="text-button"
            disabled={busy || !canMoveUp}
            onClick={() => onEdit({ action: 'move', delta: -1 })}
            aria-label={`上移第 ${position} 题`}
          >
            <ArrowUp size={15} />
          </button>
          <button
            type="button"
            className="text-button"
            disabled={busy || !canMoveDown}
            onClick={() => onEdit({ action: 'move', delta: 1 })}
            aria-label={`下移第 ${position} 题`}
          >
            <ArrowDown size={15} />
          </button>
          {!item.locked && !!item.replacementCandidates?.some((candidate) => candidate.id) && (
            <button type="button" className="text-button" disabled={busy} onClick={onReplace}>
              换一题
            </button>
          )}
          {!item.locked && (
            <button
              type="button"
              className="text-button"
              disabled={busy || !canRemove}
              onClick={() => onEdit({ action: 'remove' })}
              aria-label={`移除组卷题目 ${label}`}
            >
              <X size={16} />
            </button>
          )}
          {item.id && (
            <button
              type="button"
              className="text-button"
              onClick={() => item.id && onOpen(item.id)}
              aria-label={`打开组卷题目 ${label}`}
            >
              <ArrowUpRight size={18} />
            </button>
          )}
        </div>
      </div>
      {item.locked && (
        <div className="compose-unlock-actions" aria-label={`必考锁定：${label}`}>
          <span>仅修改本方案，试卷篮保留</span>
          <button
            type="button"
            className="text-button"
            disabled={busy}
            onClick={() => onEdit({ action: 'unlock' })}
            aria-label={`解除锁定 ${label}`}
          >
            <LockOpen size={15} />
            解除锁定
          </button>
          <button
            type="button"
            className="text-button"
            disabled={busy || !canRemove}
            onClick={() => onEdit({ action: 'unlock_remove' })}
            aria-label={`解除锁定并移除 ${label}`}
          >
            <X size={15} />
            解除锁定并移除
          </button>
        </div>
      )}
      <div id={previewId} className="compose-row-preview-body" hidden={!expanded}>
        <InlinePreview sources={sources} active={expanded} />
      </div>
    </article>
  );
}

export function CompositionQuestionList({
  items,
  busy,
  onEdit,
  onReplace,
  onOpen,
}: {
  items: CompositionQuestion[];
  busy: boolean;
  onEdit: (index: number, action: CompositionEdit) => void;
  onReplace: (index: number) => void;
  onOpen: (id: string) => void;
}) {
  return (
    <div className="compose-question-list">
      {items.map((item, index) => (
        <QuestionRow
          key={item.key || `${item.paperId}:${item.questionRef}`}
          item={item}
          index={index}
          busy={busy}
          canMoveUp={index > 0 && item.section === items[index - 1].section}
          canMoveDown={index + 1 < items.length && item.section === items[index + 1].section}
          canRemove={items.length > 1}
          onEdit={(action) => onEdit(index, action)}
          onReplace={() => onReplace(index)}
          onOpen={onOpen}
        />
      ))}
    </div>
  );
}
