import './question-dialog.css';
import { useEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import type { PreviewRole, Question } from './api';
import { SourcePreview } from './SourcePreview';

export function QuestionDialog({
  question,
  close,
  initialRole,
}: {
  question: Question;
  close: () => void;
  initialRole: PreviewRole;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [role, setRole] = useState<PreviewRole>(initialRole);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  const url = role === 'qp' ? question.qp_url : question.ms_url;
  return (
    <dialog
      ref={ref}
      className="question-dialog"
      onClose={close}
      aria-labelledby="question-dialog-title"
    >
      <header>
        <h2 id="question-dialog-title">{question.title || '第 ' + question.question_no + ' 题'}</h2>
        <button aria-label="关闭" onClick={() => ref.current?.close()}>
          <X size={18} />
        </button>
      </header>
      <div role="group" aria-label="来源">
        <button aria-pressed={role === 'qp'} onClick={() => setRole('qp')}>
          看原题
        </button>
        <button
          aria-pressed={role === 'ms'}
          onClick={() => setRole('ms')}
          disabled={!question.ms_url}
        >
          看评分标准 (MS)
        </button>
      </div>
      {url ? (
        <SourcePreview key={url} url={url} questionId={role === 'qp' ? question.id : undefined} />
      ) : (
        <p>{question.text}</p>
      )}
    </dialog>
  );
}
