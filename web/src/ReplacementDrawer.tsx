import './replacement-drawer.css';
import { useEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import { formatError, request, type Question } from './api';
import { QuestionPreview } from './QuestionPreview';

export type Replacement = {
  id?: string | null;
  paperId: string;
  questionRef: string;
  marks: number;
  year?: number;
  topic?: string;
};

export function ReplacementDrawer({
  candidates,
  busy,
  onClose,
  onChoose,
}: {
  candidates: Replacement[];
  busy: boolean;
  onClose: () => void;
  onChoose: (id: string) => void;
}) {
  const [index, setIndex] = useState(0);
  const [attempt, setAttempt] = useState(0);
  const [question, setQuestion] = useState<Question | null>(null);
  const [error, setError] = useState('');
  const ref = useRef<HTMLDialogElement>(null);
  const candidate = candidates[index];
  useEffect(() => {
    const dialog = ref.current;
    if (dialog?.showModal) dialog.showModal();
    else dialog?.setAttribute('open', '');
  }, []);
  useEffect(() => {
    setQuestion(null);
    setError('');
    if (!candidate?.id) return;
    const controller = new AbortController();
    request<Question>('/api/questions/' + encodeURIComponent(candidate.id), {
      signal: controller.signal,
    })
      .then((result) => {
        if (!controller.signal.aborted) setQuestion(result);
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(formatError(e, '暂时无法读取原卷'));
      });
    return () => controller.abort();
  }, [candidate?.id, attempt]);
  return (
    <dialog
      className="replacement-drawer"
      ref={ref}
      aria-labelledby="replacement-title"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <div className="replacement-header">
        <h2 id="replacement-title">同考点／同分值换题</h2>
        <button type="button" className="text-button" aria-label="关闭换题" onClick={onClose}>
          <X size={19} />
        </button>
      </div>
      <label>
        候选替换题
        <select value={index} onChange={(e) => setIndex(Number(e.target.value))}>
          {candidates.map((q, i) => (
            <option key={q.id || i} value={i}>
              {q.paperId} · Q{q.questionRef} · {q.marks} 分
            </option>
          ))}
        </select>
      </label>
      {candidate && (
        <>
          <p>
            {candidate.year ? `${candidate.year} 年 · ` : ''}
            {candidate.marks} 分{candidate.topic ? ` · ${candidate.topic}` : ''}
          </p>
          {error ? (
            <div role="alert" className="warning inline-alert">
              <span>{error}</span>
              <button type="button" className="secondary" onClick={() => setAttempt((n) => n + 1)}>
                重试加载
              </button>
            </div>
          ) : question ? (
            <div className="replacement-previews">
              <section aria-label="候选原题">
                <h3>原题 (QP)</h3>
                <QuestionPreview question={question} mode="qp" />
              </section>
              <section aria-label="候选评分标准">
                <h3>评分标准 (MS)</h3>
                <QuestionPreview question={question} mode="ms" />
              </section>
            </div>
          ) : (
            <p role="status">正在读取候选题原卷…</p>
          )}
          <button
            className="primary"
            type="button"
            disabled={busy || !candidate.id || question?.id !== candidate.id}
            onClick={() => {
              if (candidate.id) onChoose(candidate.id);
            }}
          >
            使用这道替换题
          </button>
        </>
      )}
    </dialog>
  );
}
