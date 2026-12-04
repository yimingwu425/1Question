import './question-dialog.css';
import { useEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import type { PreviewRole, Question } from './api';
import { ExactRegion, validRegion } from './QuestionPreview';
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
    if (ref.current?.showModal) ref.current.showModal();
    else ref.current?.setAttribute('open', '');
  }, []);
  const url = role === 'qp' ? question.qp_url : question.ms_url;
  const regions = role === 'qp' ? question.qp_regions : question.ms_regions;
  const refs = [
    ...new Set(
      question.legacy_metadata?.tags?.map((t) => t.syllabusRef || t.syllabus_ref).filter(Boolean),
    ),
  ];
  return (
    <dialog
      ref={ref}
      className="question-dialog"
      onClose={close}
      aria-labelledby="question-dialog-title"
    >
      <header>
        <h2 id="question-dialog-title">{question.title || '第 ' + question.question_no + ' 题'}</h2>
        <button
          className="secondary icon-button"
          aria-label="关闭"
          onClick={() => ref.current?.close()}
        >
          <X size={18} />
        </button>
      </header>
      <div className="q-meta">
        {[question.marks != null && `${question.marks} 分`, ...refs].filter(Boolean).join(' · ')}
      </div>
      <div role="group" aria-label="来源">
        <button className="secondary" aria-pressed={role === 'qp'} onClick={() => setRole('qp')}>
          看原题
        </button>
        <button
          className="secondary"
          aria-pressed={role === 'ms'}
          onClick={() => setRole('ms')}
          disabled={!question.ms_url && !question.ms_regions?.some(validRegion)}
        >
          看评分标准 (MS)
        </button>
      </div>
      {regions?.some(validRegion) ? (
        <div className="bank-source-preview">
          {regions.map(
            (region, index) =>
              validRegion(region) && (
                <ExactRegion
                  key={`${question.id}:${role}:${index}`}
                  id={question.id}
                  role={role}
                  region={region}
                  index={index}
                  regions={regions.length}
                />
              ),
          )}
          {url && (
            <details>
              <summary>查看完整原卷</summary>
              <SourcePreview
                key={url}
                url={url}
                questionId={role === 'qp' ? question.id : undefined}
              />
            </details>
          )}
        </div>
      ) : url ? (
        <SourcePreview key={url} url={url} questionId={role === 'qp' ? question.id : undefined} />
      ) : (
        <p>{question.text}</p>
      )}
    </dialog>
  );
}
