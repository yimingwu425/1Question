import { usePacks, defaultSubject, packFor } from './subjectPacks';
import { useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  Check,
  ChevronLeft,
  ChevronRight,
  Download,
  FileText,
  Search,
  ShoppingBag,
  SlidersHorizontal,
  X,
} from 'lucide-react';
import {
  EXPORT_FORMATS,
  exportFilename,
  type ExportFormat,
  type PreviewRole,
  type Question,
  questionSummary,
  request,
  subjectLabel,
} from './api';
import type { Composition } from './LibraryTools';
import './bank.css';
import { QuestionPreview } from './QuestionPreview';
type Filters = Record<string, string>;
export type BankState = {
  filters: Filters;
  applied: Filters;
  offset: number;
  advanced: boolean;
};
type Choice = { value: string; en: string; cn?: string };
type Options = {
  paperIds: string[];
  years: string[];
  seasons: string[];
  components: string[];
  variants: string[];
  topics: Choice[];
  subtopics: Choice[];
  tags: { subject: string; tagId: string; syllabusRef: string; en?: string; cn?: string }[];
};
const empty: Options = {
  paperIds: [],
  years: [],
  seasons: [],
  components: [],
  variants: [],
  topics: [],
  subtopics: [],
  tags: [],
};
const bilingual = (en?: string, cn?: string) =>
  en && cn && en !== cn && /[\u3400-\u9fff]/.test(cn) ? `${en} · ${cn}` : en || cn || '';
export function BankView({
  subject,
  query,
  onSubject,
  onQuery,
  onOpen,
  onOpenComposition,
  initialTag = '',
  initialState,
  onState,
  onBasketWrite,
}: {
  subject: string;
  query: string;
  onSubject: (v: string) => void;
  onQuery: (v: string) => void;
  onOpen: (q: Question, role?: PreviewRole) => void;
  onOpenComposition?: (composition: Composition) => void;
  initialTag?: string;
  initialState?: BankState;
  onState?: (state: BankState) => void;
  onBasketWrite?: (pending: boolean) => void;
}) {
  const packs = usePacks();

  const [filters, setFilters] = useState<Filters>(initialState?.filters || {}),
    [options, setOptions] = useState<Options>(empty),
    [rows, setRows] = useState<Question[]>([]),
    [total, setTotal] = useState(0),
    [offset, setOffset] = useState(initialState?.offset || 0),
    [loading, setLoading] = useState(true),
    [error, setError] = useState(''),
    [advanced, setAdvanced] = useState(initialState?.advanced || false),
    [applied, setApplied] = useState<Filters>(initialState?.applied || { subject, query });
  const [baskets, setBaskets] = useState<Record<string, Question[]>>({}),
    [basketAttempt, setBasketAttempt] = useState(0),
    [basketReady, setBasketReady] = useState(false),
    [basketSubject, setBasketSubject] = useState(subject || defaultSubject()),
    [basketOpen, setBasketOpen] = useState(false),
    [busy, setBusy] = useState(false),
    [basketError, setBasketError] = useState(''),
    [title, setTitle] = useState(''),
    [exportFormat, setExportFormat] = useState<ExportFormat>('student_pdf'),
    [saved, setSaved] = useState('');
  useEffect(() => {
    if (initialTag) {
      setFilters((f) => ({ ...f, tagId: initialTag }));
      setAdvanced(true);
    }
  }, [initialTag]);
  useEffect(
    () => onState?.({ filters, applied, offset, advanced }),
    [filters, applied, offset, advanced, onState],
  );
  useEffect(() => {
    let current = true;
    request<Options>('/api/filter-options?' + new URLSearchParams({ subject }))
      .then((r) => {
        if (current) setOptions({ ...empty, ...r });
      })
      .catch((e) => {
        if (current) setError(e.message);
      });
    return () => {
      current = false;
    };
  }, [subject]);
  useEffect(() => {
    const next: Filters = { ...filters, subject, query };
    if (
      [...new Set([...Object.keys(next), ...Object.keys(applied)])].every(
        (k) => next[k] === applied[k],
      )
    )
      return;
    const t = setTimeout(() => {
      setApplied(next);
      setOffset(0);
    }, 250);
    return () => clearTimeout(t);
  }, [filters, subject, query, applied]);
  useEffect(() => {
    let current = true;
    setLoading(true);
    setError('');
    const run = async () => {
      const p = new URLSearchParams({ ...applied, limit: '30', offset: String(offset) });
      const r = await request<{ questions: Question[]; total: number }>('/api/questions?' + p);
      if (current) {
        setRows(r.questions);
        setTotal(r.total ?? r.questions.length);
      }
    };
    run()
      .catch((e) => {
        if (current) setError(e.message);
      })
      .finally(() => {
        if (current) setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [applied, offset]);
  useEffect(() => {
    const ctrl = new AbortController();
    setBasketReady(false);
    setBasketError('');
    Promise.all(
      packs.map(async ({ id }) => {
        const { questions } = await request<{ questions: Question[] }>(
          '/api/basket?subject=' + id,
          { signal: ctrl.signal },
        );
        return [id, questions || []] as const;
      }),
    )
      .then((pairs) => {
        if (!ctrl.signal.aborted) {
          setBaskets(Object.fromEntries(pairs));
          setBasketReady(true);
        }
      })
      .catch((e) => {
        if (ctrl.signal.aborted) return;
        // One failed GET invalidates the batch; stop any siblings still in flight.
        ctrl.abort();
        setBasketError((e instanceof Error && e.message) || '暂时无法读取试卷篮');
      });
    return () => ctrl.abort();
  }, [packs, basketAttempt]);
  const basketAlert = basketError && (
    <p className="warning" role="alert">
      {basketError}
      {!basketReady && (
        <button type="button" className="secondary" onClick={() => setBasketAttempt((n) => n + 1)}>
          重试读取试卷篮
        </button>
      )}
    </p>
  );
  const field = (k: string, v: string) => setFilters((f) => ({ ...f, [k]: v }));
  async function changeBasket(code: string, qs: Question[]) {
    if (busy || !basketReady) return;
    onBasketWrite?.(true);
    setBusy(true);
    setBasketError('');
    setSaved('');
    try {
      await request('/api/basket', {
        method: 'PUT',
        body: JSON.stringify({ subject: code, ids: qs.map((q) => q.id) }),
      });
      setBaskets((b) => ({ ...b, [code]: qs }));
      setBasketSubject(code);
    } catch (e) {
      setBasketError(e instanceof Error ? e.message : '选题未能保存');
    } finally {
      onBasketWrite?.(false);
      setBusy(false);
    }
  }
  function toggle(q: Question) {
    const qs = baskets[q.subject] || [];
    void changeBasket(
      q.subject,
      qs.some((x) => x.id === q.id) ? qs.filter((x) => x.id !== q.id) : [...qs, q],
    );
  }
  const basket = baskets[basketSubject] || [],
    count = Object.values(baskets).reduce((n, qs) => n + qs.length, 0),
    hasLegacyQuestions = basket.some((q) => !q.legacy_metadata);
  async function exportBasket() {
    setBusy(true);
    setBasketError('');
    setSaved('');
    try {
      const r = await request<{ url: string; path: string; format?: string }>(
        '/api/basket/export',
        {
          method: 'POST',
          body: JSON.stringify({
            subject: basketSubject,
            ids: basket.map((q) => q.id),
            title,
            format: exportFormat,
          }),
        },
      );
      setSaved(r.path);
      const a = document.createElement('a');
      a.href = r.url;
      const actualFormat = r.format === 'complete_source_pages' ? 'zip' : exportFormat;
      a.download = exportFilename(actualFormat);
      a.click();
    } catch (e) {
      setBasketError(e instanceof Error ? e.message : '导出失败');
    } finally {
      setBusy(false);
    }
  }
  async function openInComposer() {
    if (!basket.length || busy || !basketReady) return;
    setBusy(true);
    setBasketError('');
    setSaved('');
    try {
      const plan = await request<Composition>('/api/basket/compose', {
        method: 'POST',
        body: JSON.stringify({
          subject: basketSubject,
          ids: basket.map((q) => q.id),
          title,
        }),
      });
      onOpenComposition?.(plan);
    } catch (e) {
      setBasketError(e instanceof Error ? e.message : '打开智能组卷失败');
    } finally {
      setBusy(false);
    }
  }
  function move(i: number, d: number) {
    const next = [...basket];
    [next[i], next[i + d]] = [next[i + d], next[i]];
    void changeBasket(basketSubject, next);
  }
  const select = (key: string, label: string, items: (string | Choice)[]) => (
    <label>
      {label}
      <select value={filters[key] || ''} onChange={(e) => field(key, e.target.value)}>
        <option value="">不限</option>
        {items.map((c) =>
          typeof c === 'string' ? (
            <option key={c} value={c}>
              {c}
            </option>
          ) : (
            <option key={c.value} value={c.value}>
              {bilingual(c.en, c.cn)}
            </option>
          ),
        )}
      </select>
    </label>
  );
  const rangeFields = (legend: string, fields: [string, string], min: number, max: number) => {
    const control = (key: string, label: string) => (
      <input
        type="number"
        aria-label={label + legend}
        min={min}
        max={max}
        inputMode="numeric"
        placeholder={label}
        value={filters[key] || ''}
        onChange={(event) => field(key, event.target.value)}
      />
    );
    return (
      <fieldset className="bank-range">
        <legend>{legend}</legend>
        <div>
          {control(fields[0], legend === '年份' ? '起始' : '最低')}
          <span aria-hidden="true">–</span>
          {control(fields[1], legend === '年份' ? '截止' : '最高')}
        </div>
      </fieldset>
    );
  };
  const sourceFilterCount = [
    'paperId',
    'subtopic',
    'syllabusRef',
    'season',
    'component',
    'variant',
    'sourceType',
    'sortKey',
    'sortDirection',
    'primaryOnly',
    'strictPaperSyllabus',
  ].filter((key) => filters[key]).length;
  return (
    <div className="library-page bank-view page-enter">
      <div className="page-heading">
        <div>
          <h1>题库挑题</h1>
        </div>
        <button
          className={'secondary basket-toggle ' + (basketOpen ? 'active' : '')}
          onClick={() => setBasketOpen((v) => !v)}
        >
          <ShoppingBag size={18} />
          试卷篮 <strong>{count}</strong>
        </button>
      </div>
      <div className="filter-bar">
        <div className="search-inline">
          <Search size={19} />
          <input
            aria-label="双语考点检索"
            placeholder="中文或英文考点、题干、来源…"
            value={query}
            onChange={(e) => onQuery(e.target.value)}
          />
          {query && (
            <button
              className="secondary icon-button"
              onClick={() => onQuery('')}
              aria-label="清空搜索"
            >
              <X size={16} />
            </button>
          )}
        </div>
        <select
          aria-label="学科"
          value={subject}
          onChange={(e) => {
            onSubject(e.target.value);
            setFilters({});
          }}
        >
          <option value="">所有学科</option>
          {packs.map((p) => (
            <option key={p.id} value={p.id}>
              {p.nameCn} · {p.id}
            </option>
          ))}
        </select>
        <button
          className="secondary"
          aria-expanded={advanced}
          onClick={() => setAdvanced((v) => !v)}
        >
          <SlidersHorizontal size={17} />
          高级筛选
        </button>
      </div>
      {advanced && (
        <section className="bank-advanced" aria-label="高级筛选条件">
          <div className="bank-filter-grid">
            {select(
              'paperType',
              '卷别',
              Array.from(
                new Map(
                  packs
                    .filter((p) => !subject || subject === p.id)
                    .flatMap((p) =>
                      Object.entries(p.papers).map(
                        ([value, rule]) => [value, { value, en: rule.label, cn: '' }] as const,
                      ),
                    ),
                ).values(),
              ),
            )}
            {select('topic', '章节 · Chapter', options.topics)}
            <label>
              知识点 · Learning objective
              <select
                value={filters.tagId ? `${subject}:${filters.tagId}` : ''}
                onChange={(e) => {
                  const [code, id] = e.target.value.split(':');
                  if (code && code !== subject) {
                    onSubject(code);
                    setFilters({ tagId: id || '' });
                  } else field('tagId', id || '');
                }}
              >
                <option value="">不限</option>
                {options.tags.map((t) => (
                  <option key={t.subject + t.tagId} value={`${t.subject}:${t.tagId}`}>
                    {t.subject} · {t.syllabusRef} {bilingual(t.en, t.cn)}
                  </option>
                ))}
              </select>
            </label>
            {rangeFields('年份', ['yearFrom', 'yearTo'], 1990, 2100)}
            {rangeFields('分值', ['marksMin', 'marksMax'], 0, 500)}
          </div>
          <details className="bank-source-filters">
            <summary>
              细化来源与排序{sourceFilterCount > 0 ? ` · ${sourceFilterCount} 项已选` : ''}
            </summary>
            <div className="bank-filter-grid">
              {select('paperId', '原始试卷', options.paperIds)}
              {select('subtopic', '小节 · Section', options.subtopics)}
              <label>
                考纲编号
                <input
                  value={filters.syllabusRef || ''}
                  onChange={(e) => field('syllabusRef', e.target.value)}
                  placeholder="如 2.1，包含下级考点"
                />
              </label>
              {select('season', '考季 · Season', options.seasons)}
              {select('component', '试卷组件 · Component', options.components)}
              {select('variant', '地区版本 · Variant', options.variants)}
              {select('sourceType', '来源类型', [
                { value: 'past_paper', en: 'Past paper', cn: '历年真题' },
                { value: 'specimen', en: 'Specimen', cn: '样卷' },
              ])}
              {select('sortKey', '排序字段', [
                { value: 'paper', en: 'Paper', cn: '原卷' },
                { value: 'question', en: 'Question', cn: '题号' },
                { value: 'marks', en: 'Marks', cn: '分值' },
                { value: 'chapter', en: 'Chapter', cn: '章节' },
              ])}
              {select('sortDirection', '排序方向', [
                { value: 'asc', en: 'Ascending', cn: '升序' },
                { value: 'desc', en: 'Descending', cn: '降序' },
              ])}
            </div>
            <div className="bank-filter-checks">
              {[
                ['primaryOnly', '仅匹配主要考点'],
                ['strictPaperSyllabus', '仅本学科考纲范围'],
              ].map(([k, label]) => (
                <label key={k}>
                  <input
                    type="checkbox"
                    checked={filters[k] === 'true'}
                    onChange={(e) => field(k, e.target.checked ? 'true' : '')}
                  />
                  {label}
                </label>
              ))}
            </div>
          </details>
          <div className="bank-filter-checks">
            <button
              className="text-button"
              onClick={() => {
                setFilters({});
                onQuery('');
                onSubject('');
              }}
            >
              清除全部条件
            </button>
          </div>
          <details className="bank-review-filter">
            <summary>包含待复核条目</summary>
            <label>
              <input
                type="checkbox"
                checked={filters.includePending === 'true'}
                onChange={(e) => field('includePending', e.target.checked ? 'true' : '')}
              />
              在结果中显示待复核或低可信度的条目
            </label>
          </details>
        </section>
      )}
      <div className={'bank-content ' + (basketOpen ? 'with-basket' : '')}>
        <section>
          <p className="bank-result-count" aria-live="polite">
            {loading ? '正在检索题库…' : `${total.toLocaleString()} 道匹配题目`}
          </p>
          {error ? (
            <p role="alert" className="warning">
              检索失败：{error}
            </p>
          ) : !loading && !rows.length ? (
            <div className="empty">
              <FileText />
              <h3>没有匹配的题目</h3>
              <p>调整章节、年份或关键词后再试。</p>
            </div>
          ) : (
            <div className="question-list">
              {rows.map((q) => {
                const inBasket = (baskets[q.subject] || []).some((x) => x.id === q.id);
                const tag = q.legacy_metadata?.tags?.[0];
                return (
                  <article className="bank-question" key={q.id}>
                    <button className="question-row secondary" onClick={() => onOpen(q)}>
                      <div className="q-number">
                        {q.question_no && q.question_no.length <= 5 ? (
                          q.question_no
                        ) : (
                          <FileText size={22} />
                        )}
                      </div>
                      <div>
                        <div className="q-meta">
                          {subjectLabel(q.subject)} ·{' '}
                          {q.topics?.[0] ||
                            tag?.knowledge_point_cn ||
                            tag?.topic_cn ||
                            tag?.syllabusRef ||
                            tag?.syllabus_ref ||
                            (q.status === 'unclassified' ? '未标考纲' : '待标注考点')}
                        </div>
                        <h3>{q.title || q.source || q.id}</h3>
                        {(q.status === 'reviewed' ||
                          q.status === 'agent_verified' ||
                          q.is_demo) && <p>{questionSummary(q)}</p>}
                        <span className="q-source">
                          {q.source || '来源待核对'}
                          {q.marks != null && ` · ${q.marks} 分`}
                        </span>
                      </div>
                      <ArrowUpRight size={20} />
                    </button>
                    <QuestionPreview question={q} onOpen={(role) => onOpen(q, role)} />
                    <button
                      className={'secondary basket-add ' + (inBasket ? 'added' : '')}
                      aria-label={(inBasket ? '移出试卷篮 ' : '加入试卷篮 ') + (q.title || q.id)}
                      disabled={busy || !basketReady}
                      onClick={() => toggle(q)}
                    >
                      {inBasket ? <Check size={16} /> : <ShoppingBag size={16} />}
                      <span>{inBasket ? '已选' : '选题'}</span>
                    </button>
                  </article>
                );
              })}
            </div>
          )}
          <div className="pagination">
            <button
              className="secondary"
              disabled={offset === 0 || loading}
              onClick={() => setOffset((n) => Math.max(0, n - 30))}
            >
              <ChevronLeft size={16} />
              上一页
            </button>
            <span>
              第 {Math.floor(offset / 30) + 1} / {Math.max(1, Math.ceil(total / 30))} 页 · 共{' '}
              {total} 题
            </span>
            <button
              className="secondary"
              disabled={offset + 30 >= total || loading}
              onClick={() => setOffset((n) => n + 30)}
            >
              下一页
              <ChevronRight size={16} />
            </button>
          </div>
        </section>
        {basketOpen && (
          <aside className="paper-basket">
            <div className="basket-heading">
              <div>
                <h2>我的试卷篮</h2>
                <p>按小问保存，最多 200 题／学科。</p>
              </div>
              <button
                className="secondary icon-button"
                onClick={() => setBasketOpen(false)}
                aria-label="收起试卷篮"
              >
                <X size={17} />
              </button>
            </div>
            <select
              aria-label="试卷篮学科"
              value={basketSubject}
              onChange={(e) => {
                setBasketSubject(e.target.value);
                setSaved('');
              }}
            >
              {packs.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.nameCn} · {p.id}
                </option>
              ))}
            </select>
            <p className="basket-total">
              {basket.length} 道题 · {basket.reduce((n, q) => n + (q.marks || 0), 0)} 分
            </p>
            {!basket.length && <p className="quiet">点击题目旁的“选题”，把想练的题放在这里。</p>}
            <ol>
              {basket.map((q, i) => (
                <li key={q.id}>
                  <button className="text-button basket-open-question" onClick={() => onOpen(q)}>
                    <strong>{q.source}</strong>
                    <span>
                      第 {q.question_no} 题 · {q.marks} 分
                    </span>
                  </button>
                  <div>
                    <button
                      className="secondary icon-button"
                      aria-label={'上移 ' + q.id}
                      disabled={i === 0 || busy || !basketReady}
                      onClick={() => move(i, -1)}
                    >
                      <ArrowUp size={14} />
                    </button>
                    <button
                      className="secondary icon-button"
                      aria-label={'下移 ' + q.id}
                      disabled={i === basket.length - 1 || busy || !basketReady}
                      onClick={() => move(i, 1)}
                    >
                      <ArrowDown size={14} />
                    </button>
                    <button
                      className="secondary icon-button"
                      aria-label={'移除 ' + q.id}
                      disabled={busy || !basketReady}
                      onClick={() => toggle(q)}
                    >
                      <X size={14} />
                    </button>
                  </div>
                </li>
              ))}
            </ol>
            <label>
              练习标题
              <input
                placeholder="可选"
                maxLength={120}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
            </label>
            <label>
              导出格式
              <select
                aria-label="导出格式"
                value={exportFormat}
                disabled={busy || !basketReady}
                onChange={(e) => setExportFormat(e.target.value as ExportFormat)}
              >
                {EXPORT_FORMATS.map((option) => (
                  <option key={option.value} value={option.value}>
                    {option.label}
                  </option>
                ))}
              </select>
            </label>
            <div className="basket-actions">
              <button
                type="button"
                className="primary"
                disabled={!basket.length || busy || !basketReady}
                onClick={() => void exportBasket()}
              >
                <Download size={16} />
                {busy ? '正在处理…' : '导出自选练习'}
              </button>
              <button
                type="button"
                className="secondary"
                disabled={!basket.length || busy || !basketReady}
                onClick={() => void openInComposer()}
              >
                <FileText size={16} />
                在智能组卷中打开
              </button>
            </div>
            {hasLegacyQuestions ? (
              <p className="quiet" role="note">
                当前试卷篮包含未迁移旧题，将按完整原卷页导出 ZIP 包。不同卷别请分别组卷。
              </p>
            ) : (
              <p className="quiet">
                可直接导出单份 PDF，或在智能组卷中调整排版与预览。不同卷别请分别组卷。
              </p>
            )}
            {basketAlert}
            {saved && (
              <p className="basket-saved" role="status">
                练习已保存到：
                <br />
                {saved}
              </p>
            )}
          </aside>
        )}
      </div>
      {!basketOpen && basketAlert}
    </div>
  );
}
