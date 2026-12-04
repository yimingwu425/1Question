import { useCallback, useEffect, useRef, useState } from 'react';
import { request } from './api';
import './print-preview.css';

const documents = [
  ['student', '学生试卷'],
  ['mark_scheme', '评分标准'],
  ['summary', '考纲分布统计'],
] as const;

type PreviewDocument = (typeof documents)[number][0];
type Preview = {
  document: PreviewDocument;
  totalPages: number;
  pages: { page: number; url: string }[];
};

export function PrintPreview({ compositionId }: { compositionId: string }) {
  return <PrintPreviewPage key={compositionId} compositionId={compositionId} />;
}

function PrintPreviewPage({ compositionId }: { compositionId: string }) {
  const [document, setDocument] = useState<PreviewDocument>('student');
  const [currentPages, setCurrentPages] = useState<Record<PreviewDocument, number>>({
    student: 1,
    mark_scheme: 1,
    summary: 1,
  });
  const page = currentPages[document];
  const documentLabel = documents.find(([kind]) => kind === document)?.[1];
  const [data, setData] = useState<Partial<Record<PreviewDocument, Preview>>>({});
  const [failure, setFailure] = useState<{
    document: PreviewDocument;
    page: number;
    message: string;
  } | null>(null);
  const [attempt, retry] = useState(0);
  const current = data[document];
  const image = current?.pages.find((value) => value.page === page);
  const cached = image !== undefined;
  const [zoomed, setZoomed] = useState(false);
  const pending = useRef(new Map<string, Promise<void>>());
  const lifetime = useRef(new AbortController());
  useEffect(() => {
    const controller = new AbortController();
    lifetime.current = controller;
    const requests = pending.current;
    return () => {
      controller.abort();
      requests.clear();
    };
  }, []);
  const load = useCallback(
    (kind: PreviewDocument, n: number, warm = false) => {
      const key = kind + ':' + n;
      const existing = pending.current.get(key);
      if (existing) return existing;
      const signal = lifetime.current.signal;
      const task = request<Preview>(
        '/api/compositions/' + encodeURIComponent(compositionId) + '/render-preview',
        { method: 'POST', body: JSON.stringify({ document: kind, pages: [n] }), signal },
      )
        .then((response) => {
          if (signal.aborted) return;
          if (!response.pages.some((entry) => entry.page === n))
            throw new Error('预览缺少请求的页面。');
          if (warm) for (const entry of response.pages) new Image().src = entry.url;
          setData((old) => {
            const pages = new Map(old[kind]?.pages.map((p) => [p.page, p]));
            for (const entry of response.pages) pages.set(entry.page, entry);
            return { ...old, [kind]: { ...response, pages: Array.from(pages.values()) } };
          });
        })
        .finally(() => {
          if (!signal.aborted) pending.current.delete(key);
        });
      pending.current.set(key, task);
      return task;
    },
    [compositionId],
  );
  useEffect(() => {
    if (cached) return;
    let active = true;
    setFailure(null);
    void load(document, page).catch((cause: unknown) => {
      if (active)
        setFailure({
          document,
          page,
          message: cause instanceof Error ? cause.message : '无法读取打印预览。',
        });
    });
    return () => {
      active = false;
    };
  }, [load, document, page, attempt, cached]);
  useEffect(() => {
    if (!cached || !current) return;
    for (const n of [page + 1, page - 1]) {
      if (n > 0 && n <= current.totalPages && !current.pages.some((p) => p.page === n))
        void load(document, n, true).catch(() => {});
    }
  }, [load, document, current, cached, page]);
  const error = failure?.document === document && failure.page === page ? failure.message : '';
  const turn = (offset: number) =>
    setCurrentPages((old) => ({ ...old, [document]: old[document] + offset }));

  return (
    <section className="print-preview" aria-label="打印预览">
      <div className="print-preview__documents" role="group" aria-label="预览文档">
        {documents.map(([kind, label]) => (
          <button
            className="secondary"
            key={kind}
            type="button"
            aria-pressed={document === kind}
            onClick={() => setDocument(kind)}
          >
            {label}
          </button>
        ))}
      </div>
      <header className="print-preview__actions">
        <button className="secondary" type="button" disabled={page <= 1} onClick={() => turn(-1)}>
          上一页
        </button>
        <span aria-live="polite">
          第 {page} 页{current ? ` / 共 ${current.totalPages} 页` : ''}
        </span>
        <button
          type="button"
          className="secondary"
          disabled={!current || page >= current.totalPages}
          onClick={() => turn(1)}
        >
          下一页
        </button>
        <button
          className="secondary"
          type="button"
          aria-pressed={zoomed}
          onClick={() => setZoomed((v) => !v)}
        >
          {zoomed ? '适应宽度' : '放大视图'}
        </button>
      </header>
      <div
        className={'print-preview__sheet' + (zoomed ? ' is-zoomed' : '')}
        aria-busy={!image && !error}
      >
        {error ? (
          <div role="alert">
            <p>{error}</p>
            <button className="secondary" type="button" onClick={() => retry((n) => n + 1)}>
              重试
            </button>
          </div>
        ) : image ? (
          <img src={image.url} alt={`${documentLabel}真实打印预览，第 ${page} 页`} />
        ) : (
          <p role="status">正在生成与导出一致的打印页面…</p>
        )}
      </div>
    </section>
  );
}
