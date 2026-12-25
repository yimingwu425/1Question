import './question-preview.css';
import { useEffect, useRef, useState } from 'react';
import { ArrowUpRight, FileText, LoaderCircle } from 'lucide-react';
import { type PdfRegion, type PreviewRole, type Question, request } from './api';
type Focus = {
  located: boolean;
  page?: number;
  y?: number;
  questionNo?: string;
  pageWidth?: number;
  pageHeight?: number;
  endY?: number;
};
// Keep lazy source lookups from spawning one PDF engine per result on a page.
let active = 0;
const queue: (() => void)[] = [];
async function slot<T>(work: () => Promise<T>): Promise<T> {
  if (active >= 3) await new Promise<void>((resolve) => queue.push(resolve));
  active++;
  try {
    return await work();
  } finally {
    active--;
    queue.shift()?.();
  }
}
export function QuestionPreview({
  question: q,
  onOpen,
  mode,
}: {
  question: Question;
  onOpen?: (role: PreviewRole) => void;
  mode?: PreviewRole;
}) {
  const [selected, setSelected] = useState<PreviewRole>('qp');
  const canShowMs = !!(q.ms_file_id || q.ms_url || q.ms_regions?.length);
  const role = mode ?? (canShowMs ? selected : 'qp');
  const regions = role === 'qp' ? q.qp_regions : q.ms_regions;
  const region = regions?.[0];
  const open = onOpen ? () => onOpen(role) : undefined;
  return (
    <div className="bank-source-preview">
      {!mode && canShowMs && (
        <div className="bank-source-switch" role="group" aria-label="题目来源预览">
          <button
            className="secondary"
            type="button"
            aria-pressed={role === 'qp'}
            onClick={() => setSelected('qp')}
          >
            看原题
          </button>
          <button
            className="secondary"
            type="button"
            aria-pressed={role === 'ms'}
            onClick={() => setSelected('ms')}
          >
            看评分标准 (MS)
          </button>
        </div>
      )}
      {region && validRegion(region) ? (
        <ExactRegion
          key={`${q.id}:${role}:${region.page}:${region.bbox.join(',')}:${region.page_rotation ?? 0}`}
          id={q.id}
          role={role}
          region={region}
          regions={regions!.length}
          onOpen={open}
        />
      ) : (
        <LegacyPreview key={q.id + role} question={q} role={role} onOpen={open} />
      )}
    </div>
  );
}

export function validRegion({ page, bbox, page_width: w, page_height: h }: PdfRegion) {
  if (!Array.isArray(bbox) || bbox.length !== 4) return false;
  const [x0, y0, x1, y1] = bbox;
  return (
    Number.isInteger(page) &&
    page > 0 &&
    [x0, y0, x1, y1, w, h].every(Number.isFinite) &&
    0 <= x0 &&
    x0 < x1 &&
    x1 <= w &&
    0 <= y0 &&
    y0 < y1 &&
    y1 <= h
  );
}

export function ExactRegion({
  id,
  role,
  region,
  regions,
  index = 0,
  onOpen,
}: {
  id: string;
  role: PreviewRole;
  region: PdfRegion;
  regions: number;
  index?: number;
  onOpen?: () => void;
}) {
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading');
  const [attempt, setAttempt] = useState(0);
  const [x0, y0, x1, y1] = region.bbox;
  const sideways = region.page_rotation === 90 || region.page_rotation === 270;
  const [width, height] = sideways ? [y1 - y0, x1 - x0] : [x1 - x0, y1 - y0];
  const label = role === 'qp' ? '原题' : '评分标准';
  const baseSrc = `/api/questions/${encodeURIComponent(id)}/regions/${role}/${index}`;
  const src = attempt > 0 ? `${baseSrc}?retry=${attempt}` : baseSrc;
  return (
    <>
      <div className="bank-source-caption">
        <span>
          <FileText size={13} />
          {label}截图 · 第 {region.page} 页{regions > 1 && ` · 共 ${regions} 个区域`}
        </span>
        {onOpen && (
          <button className="text-button" onClick={onOpen}>
            {role === 'qp' ? '展开原卷' : '展开评分标准'}
            <ArrowUpRight size={13} />
          </button>
        )}
      </div>
      <div className="bank-source-window is-exact" tabIndex={0} aria-label={`${label}截图`}>
        <div className="bank-source-exact" style={{ aspectRatio: `${width} / ${height}` }}>
          {state !== 'failed' && (
            <img
              key={attempt}
              src={src}
              alt={`${label}第 ${region.page} 页指定区域`}
              loading="lazy"
              decoding="async"
              onLoad={() => setState('ready')}
              onError={() => setState('failed')}
            />
          )}
          {state !== 'ready' && (
            <div className="bank-source-placeholder">
              {state === 'failed' ? (
                <>
                  <p role="status">原卷图片暂时无法显示</p>
                  <div className="bank-source-actions">
                    <button
                      type="button"
                      className="secondary"
                      onClick={() => {
                        setState('loading');
                        setAttempt((n) => n + 1);
                      }}
                    >
                      重试加载
                    </button>
                    {onOpen && (
                      <button type="button" className="text-button" onClick={onOpen}>
                        打开完整原文
                        <ArrowUpRight size={14} />
                      </button>
                    )}
                  </div>
                </>
              ) : (
                '正在载入…'
              )}
            </div>
          )}
        </div>
      </div>
    </>
  );
}

function LegacyPreview({
  question: q,
  role,
  onOpen,
}: {
  question: Question;
  role: PreviewRole;
  onOpen?: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(false),
    [focus, setFocus] = useState<Focus | null>(null),
    [ready, setReady] = useState(false),
    [failed, setFailed] = useState(false);
  const url = role === 'qp' ? q.qp_url : q.ms_url;
  const file =
    (role === 'qp' ? q.qp_file_id : q.ms_file_id) || url?.match(/^\/api\/files\/([^#?]+)/)?.[1];
  const hintedPage =
    (role === 'qp' ? q.qp_pages : q.ms_pages)?.[0] || Number(url?.match(/#page=(\d+)/)?.[1] || 1);
  const label = role === 'qp' ? '原卷' : '评分标准';
  const page =
    focus?.located && Number.isInteger(focus.page) && focus.page! > 0 ? focus.page! : hintedPage;
  useEffect(() => {
    setReady(false);
    setFailed(false);
  }, [file, page]);
  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    if (typeof IntersectionObserver === 'undefined') {
      setVisible(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setVisible(true);
          observer.disconnect();
        }
      },
      { rootMargin: '240px' },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [q.id]);
  useEffect(() => {
    let current = true;
    if (!visible || !file || role !== 'qp') return;
    slot(async () => {
      if (!current) return;
      try {
        const result = await request<Focus>(
          '/api/questions/' + encodeURIComponent(q.id) + '/focus',
        );
        if (current) setFocus(result);
      } catch {
        if (current) setFocus({ located: false });
      }
    });
    return () => {
      current = false;
    };
  }, [visible, file, q.id, role]);
  const w = focus?.pageWidth || 0,
    h = focus?.pageHeight || 0;
  const located = !!(focus?.located && focus.page === page && focus.y != null && w > 0 && h > 0);
  const top = located ? Math.max(0, focus!.y! - 12) : 0;
  const bottom =
    located && focus!.endY != null && focus!.endY > top + 20 ? Math.min(h, focus!.endY) : h;
  const crop = located && bottom > top + 20;
  const verified = q.status === 'reviewed' || q.status === 'agent_verified' || q.is_demo;
  return (
    <div ref={ref}>
      {file ? (
        <>
          <div className="bank-source-caption">
            <span>
              <FileText size={13} />
              {label}截图 · 第 {page} 页
              {crop
                ? ` · 第 ${q.question_no || focus?.questionNo} 题位置`
                : focus
                  ? ' · 题号位置待核对'
                  : ''}
            </span>
            {onOpen && (
              <button className="text-button" onClick={onOpen}>
                {role === 'qp' ? '展开原卷' : '展开评分标准'}
                <ArrowUpRight size={13} />
              </button>
            )}
          </div>
          <div
            className={'bank-source-window is-legacy ' + (crop ? 'is-located' : 'is-full-page')}
            tabIndex={0}
            aria-label={`第 ${q.question_no || ''} 题${label}截图，可滚动查看`}
          >
            {!ready && !failed && (
              <div className="bank-source-loading">
                <LoaderCircle size={16} />
                {visible ? '正在载入真实题面…' : '原卷题面预览'}
              </div>
            )}
            {visible && !failed && (
              <div
                className={crop ? 'bank-source-crop' : 'bank-source-full'}
                style={crop ? { paddingBottom: `${((bottom - top) / w) * 100}%` } : undefined}
              >
                <img
                  src={`/api/files/${encodeURIComponent(file)}/pages/${page}`}
                  alt={`${q.source || q.subject} 第 ${q.question_no || ''} 题所在${label}第 ${page} 页`}
                  loading="lazy"
                  onLoad={() => setReady(true)}
                  onError={() => setFailed(true)}
                  style={crop ? { transform: `translateY(-${(top / h) * 100}%)` } : undefined}
                />
              </div>
            )}
            {failed && (
              <div className="bank-source-unavailable">
                <FileText size={19} />
                <p>原卷图片暂时无法显示</p>
                {onOpen && (
                  <button className="text-button" onClick={onOpen}>
                    打开完整原文
                    <ArrowUpRight size={14} />
                  </button>
                )}
              </div>
            )}
          </div>
          <p className="bank-source-note">
            {crop
              ? '题面直接来自原卷。跨页内容和共用材料可展开查看。'
              : '显示原卷页面，可能含相邻题。请按题号核对，或展开原文。'}
          </p>
        </>
      ) : role === 'qp' && verified && q.text ? (
        <p className="bank-verified-stem">{q.text}</p>
      ) : (
        <div className="bank-source-unavailable">
          <p>{role === 'qp' ? '原题' : '评分标准'}文件尚未关联。</p>
          {onOpen && (
            <button className="text-button" onClick={onOpen}>
              查看来源信息
              <ArrowUpRight size={14} />
            </button>
          )}
        </div>
      )}
    </div>
  );
}
