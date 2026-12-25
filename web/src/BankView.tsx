import { usePacks, defaultSubject } from './subjectPacks';
import { memo, useCallback, useEffect, useMemo, useState } from 'react';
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
  formatError,
  type ExportFormat,
  type PreviewRole,
  type Question,
  questionSummary,
  request,
  subjectLabel,
} from './api';
import type { Composition } from './LibraryTools';
import './bank.css';
import { EmptyLibraryState } from './EmptyLibraryState';
import { MultiFacetSelect, type FacetOption } from './MultiFacetSelect';
import { QuestionPreview } from './QuestionPreview';

type FilterValue = string | string[];
type Filters = Record<string, FilterValue>;
export type BankState = {
  filters: Filters;
  applied: Filters;
  offset: number;
  advanced: boolean;
};

const selectedValues = (f: Filters, key: string): string[] => {
  const v = f[key];
  return Array.isArray(v) ? v.filter(Boolean) : v ? [v] : [];
};
const scalarValue = (f: Filters, key: string): string => {
  const v = f[key];
  return Array.isArray(v) ? v[0] || '' : v || '';
};
const filtersEqual = (a: Filters, b: Filters): boolean => {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  for (const k of keys) {
    const av = a[k];
    const bv = b[k];
    if (Array.isArray(av) || Array.isArray(bv)) {
      const aa = Array.isArray(av) ? av.filter(Boolean) : av ? [av] : [];
      const bb = Array.isArray(bv) ? bv.filter(Boolean) : bv ? [bv] : [];
      if (aa.length !== bb.length || aa.some((x, i) => x !== bb[i])) return false;
    } else if ((av || '') !== (bv || '')) {
      return false;
    }
  }
  return true;
};
const serializeQuestionsParams = (applied: Filters, limit: number, offset: number) => {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(applied)) {
    if (Array.isArray(v)) {
      for (const item of v) {
        if (item) p.append(k, item);
      }
    } else if (v) {
      p.append(k, v);
    }
  }
  p.set('limit', String(limit));
  p.set('offset', String(offset));
  return p;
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

const BankQuestionItem = memo(function BankQuestionItem({
  question: q,
  inBasket,
  disabled,
  onOpen,
  onToggle,
}: {
  question: Question;
  inBasket: boolean;
  disabled: boolean;
  onOpen: (q: Question, role?: PreviewRole) => void;
  onToggle: (q: Question) => void;
}) {
  const tag = q.legacy_metadata?.tags?.[0];
  return (
    <article className="bank-question">
      <button type="button" className="question-row" onClick={() => onOpen(q)}>
        <div className="q-number">
          {q.question_no && q.question_no.length <= 5 ? q.question_no : <FileText size={22} />}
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
          {(q.status === 'reviewed' || q.status === 'agent_verified' || q.is_demo) && (
            <p>{questionSummary(q)}</p>
          )}
          <span className="q-source">
            {q.source || '来源待核对'}
            {q.marks != null && ` · ${q.marks} 分`}
          </span>
        </div>
        <ArrowUpRight size={20} />
      </button>
      <QuestionPreview question={q} onOpen={(role) => onOpen(q, role)} />
      <button
        type="button"
        className={'secondary basket-add ' + (inBasket ? 'added' : '')}
        aria-label={(inBasket ? '移出试卷篮 ' : '加入试卷篮 ') + (q.title || q.id)}
        disabled={disabled}
        onClick={() => onToggle(q)}
      >
        {inBasket ? <Check size={16} /> : <ShoppingBag size={16} />}
        <span>{inBasket ? '已选' : '选题'}</span>
      </button>
    </article>
  );
});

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
  libraryCount,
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
  libraryCount?: number | null;
}) {
  const packs = usePacks();
  const isEmptyLibrary = libraryCount === 0;

  const [filters, setFilters] = useState<Filters>(initialState?.filters || {}),
    [options, setOptions] = useState<Options>(empty),
    [rows, setRows] = useState<Question[]>([]),
    [total, setTotal] = useState(0),
    [offset, setOffset] = useState(initialState?.offset || 0),
    [loading, setLoading] = useState(true),
    [error, setError] = useState(''),
    [filterError, setFilterError] = useState(''),
    [filterAttempt, setFilterAttempt] = useState(0),
    [searchAttempt, setSearchAttempt] = useState(0),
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
      setFilters((f) => ({ ...f, tagId: [initialTag] }));
      setAdvanced(true);
    }
  }, [initialTag]);
  useEffect(
    () => onState?.({ filters, applied, offset, advanced }),
    [filters, applied, offset, advanced, onState],
  );
  useEffect(() => {
    if (isEmptyLibrary) return;
    let current = true;
    setFilterError('');
    request<Options>('/api/filter-options?' + new URLSearchParams({ subject }))
      .then((r) => {
        if (current) setOptions({ ...empty, ...r });
      })
      .catch((e) => {
        if (current) setFilterError(formatError(e, '筛选条件加载失败'));
      });
    return () => {
      current = false;
    };
  }, [isEmptyLibrary, subject, filterAttempt]);
  useEffect(() => {
    const next: Filters = { ...filters, subject, query };
    if (filtersEqual(next, applied)) return;
    const t = setTimeout(() => {
      setApplied(next);
      setOffset(0);
    }, 250);
    return () => clearTimeout(t);
  }, [filters, subject, query, applied]);
  useEffect(() => {
    if (isEmptyLibrary) {
      setLoading(false);
      setRows([]);
      setTotal(0);
      setError('');
      return;
    }
    let current = true;
    setLoading(true);
    setError('');
    const run = async () => {
      const p = serializeQuestionsParams(applied, 30, offset);
      const r = await request<{ questions: Question[]; total: number }>('/api/questions?' + p);
      if (current) {
        setRows(r.questions);
        setTotal(r.total ?? r.questions.length);
      }
    };
    run()
      .catch((e) => {
        if (current) setError(formatError(e));
      })
      .finally(() => {
        if (current) setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [isEmptyLibrary, applied, offset, searchAttempt]);
  useEffect(() => {
    if (isEmptyLibrary) return;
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
        ctrl.abort();
        setBasketError(formatError(e, '暂时无法读取试卷篮'));
      });
    return () => ctrl.abort();
  }, [isEmptyLibrary, packs, basketAttempt]);

  const basketAlert = basketError && (
    <div className="warning inline-alert" role="alert">
      <span>{basketError}</span>
      {!basketReady && (
        <button type="button" className="secondary" onClick={() => setBasketAttempt((n) => n + 1)}>
          重试读取试卷篮
        </button>
      )}
    </div>
  );
  const field = (k: string, v: string) =>
    setFilters((f) => {
      if (!v) {
        const rest = { ...f };
        delete rest[k];
        return rest;
      }
      return { ...f, [k]: v };
    });
  const toggleFacet = (k: string, val: string) =>
    setFilters((f) => {
      const cur = selectedValues(f, k);
      const next = cur.includes(val) ? cur.filter((x) => x !== val) : [...cur, val];
      if (!next.length) {
        const rest = { ...f };
        delete rest[k];
        return rest;
      }
      return { ...f, [k]: next };
    });
  const clearFacet = (k: string) =>
    setFilters((f) => {
      const rest = { ...f };
      delete rest[k];
      return rest;
    });
  const applyImmediately = (nextFilters: Filters, nextSubject = subject, nextQuery = query) => {
    setFilters(nextFilters);
    setApplied({ ...nextFilters, subject: nextSubject, query: nextQuery });
    setOffset(0);
  };
  const removeChip = (key: string, val?: string) => {
    const next: Filters = { ...filters };
    if (val !== undefined && Array.isArray(next[key])) {
      const remaining = (next[key] as string[]).filter((x) => x !== val);
      if (remaining.length) next[key] = remaining;
      else delete next[key];
    } else {
      delete next[key];
    }
    applyImmediately(next);
  };
  const clearAllChips = () => applyImmediately({});
  const resetAllConditions = () => {
    onQuery('');
    onSubject('');
    applyImmediately({}, '', '');
  };

  const changeBasket = useCallback(
    async (code: string, qs: Question[]) => {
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
        setBasketError(formatError(e, '选题未能保存'));
      } finally {
        onBasketWrite?.(false);
        setBusy(false);
      }
    },
    [busy, basketReady, onBasketWrite],
  );

  const toggle = useCallback(
    (q: Question) => {
      const qs = baskets[q.subject] || [];
      void changeBasket(
        q.subject,
        qs.some((x) => x.id === q.id) ? qs.filter((x) => x.id !== q.id) : [...qs, q],
      );
    },
    [baskets, changeBasket],
  );

  const basketIdSet = useMemo(() => {
    const set = new Set<string>();
    for (const qs of Object.values(baskets)) {
      for (const q of qs) set.add(`${q.subject}\0${q.id}`);
    }
    return set;
  }, [baskets]);

  const basket = baskets[basketSubject] || [],
    count = Object.values(baskets).reduce((n, qs) => n + qs.length, 0),
    hasLegacyQuestions = basket.some((q) => !q.legacy_metadata),
    effectiveFormat: ExportFormat = hasLegacyQuestions ? 'zip' : exportFormat;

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
            format: effectiveFormat,
          }),
        },
      );
      setSaved(r.path);
      const a = document.createElement('a');
      a.href = r.url;
      const actualFormat = r.format === 'complete_source_pages' ? 'zip' : effectiveFormat;
      a.download = exportFilename(actualFormat);
      a.click();
    } catch (e) {
      setBasketError(formatError(e, '导出失败'));
    } finally {
      setBusy(false);
    }
  }
  async function openInComposer() {
    if (!basket.length || busy || !basketReady || hasLegacyQuestions) return;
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
      setBasketError(formatError(e, '打开智能组卷失败'));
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
      <select value={scalarValue(filters, key)} onChange={(e) => field(key, e.target.value)}>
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
        value={scalarValue(filters, key)}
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
  const paperTypeOptions: FacetOption[] = useMemo(
    () =>
      Array.from(
        new Map(
          packs
            .filter((p) => !subject || subject === p.id)
            .flatMap((p) =>
              Object.entries(p.papers).map(
                ([value, rule]) => [value, { value, label: rule.label }] as const,
              ),
            ),
        ).values(),
      ),
    [packs, subject],
  );
  const toFacetOptions = (items: (string | Choice)[]): FacetOption[] =>
    items.map((c) =>
      typeof c === 'string'
        ? { value: c, label: c }
        : { value: c.value, label: bilingual(c.en, c.cn) },
    );
  const topicOptions = useMemo(() => toFacetOptions(options.topics), [options.topics]);
  const tagOptions: FacetOption[] = useMemo(
    () =>
      options.tags.map((t) => ({
        key: `${t.subject}:${t.tagId}`,
        value: subject ? t.tagId : `${t.subject}:${t.tagId}`,
        label: `${t.subject} · ${t.syllabusRef} ${bilingual(t.en, t.cn)}`.trim(),
      })),
    [options.tags, subject],
  );
  const paperIdOptions = useMemo(() => toFacetOptions(options.paperIds), [options.paperIds]);
  const subtopicOptions = useMemo(() => toFacetOptions(options.subtopics), [options.subtopics]);
  const seasonOptions = useMemo(() => toFacetOptions(options.seasons), [options.seasons]);
  const componentOptions = useMemo(() => toFacetOptions(options.components), [options.components]);
  const variantOptions = useMemo(() => toFacetOptions(options.variants), [options.variants]);
  const sourceTypeOptions: FacetOption[] = useMemo(
    () => [
      { value: 'past_paper', label: bilingual('Past paper', '历年真题') },
      { value: 'specimen', label: bilingual('Specimen', '样卷') },
    ],
    [],
  );
  const sortKeyLabels: Record<string, string> = {
    paper: '原卷',
    question: '题号',
    marks: '分值',
    chapter: '章节',
  };
  const sortDirLabels: Record<string, string> = {
    asc: '升序',
    desc: '降序',
  };
  const multiFacetDefs: [string, string, FacetOption[]][] = [
    ['paperType', '卷别', paperTypeOptions],
    ['topic', '章节', topicOptions],
    ['tagId', '知识点', tagOptions],
    ['paperId', '原卷', paperIdOptions],
    ['subtopic', '小节', subtopicOptions],
    ['season', '考季', seasonOptions],
    ['component', '组件', componentOptions],
    ['variant', '版本', variantOptions],
    ['sourceType', '来源', sourceTypeOptions],
  ];
  const activeChips: { id: string; key: string; value?: string; label: string }[] = [];
  for (const [key, prefix, opts] of multiFacetDefs) {
    for (const val of selectedValues(filters, key)) {
      const optLabel = opts.find((o) => o.value === val)?.label || val;
      activeChips.push({ id: `${key}:${val}`, key, value: val, label: `${prefix}: ${optLabel}` });
    }
  }
  for (const [key, prefix] of [
    ['yearFrom', '起始年份'],
    ['yearTo', '截止年份'],
    ['marksMin', '最低分值'],
    ['marksMax', '最高分值'],
    ['syllabusRef', '考纲编号'],
  ] as const) {
    const val = scalarValue(filters, key);
    if (val) activeChips.push({ id: `${key}:${val}`, key, label: `${prefix}: ${val}` });
  }
  const sortKeyVal = scalarValue(filters, 'sortKey');
  if (sortKeyVal) {
    activeChips.push({
      id: `sortKey:${sortKeyVal}`,
      key: 'sortKey',
      label: `排序: ${sortKeyLabels[sortKeyVal] || sortKeyVal}`,
    });
  }
  const sortDirVal = scalarValue(filters, 'sortDirection');
  if (sortDirVal) {
    activeChips.push({
      id: `sortDirection:${sortDirVal}`,
      key: 'sortDirection',
      label: `方向: ${sortDirLabels[sortDirVal] || sortDirVal}`,
    });
  }
  for (const [key, label] of [
    ['primaryOnly', '仅主要考点'],
    ['strictPaperSyllabus', '仅本学科考纲'],
    ['includePending', '包含待复核'],
  ] as const) {
    if (scalarValue(filters, key) === 'true') {
      activeChips.push({ id: key, key, label });
    }
  }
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
  ].reduce((sum, key) => sum + selectedValues(filters, key).length, 0);

  if (isEmptyLibrary) {
    return (
      <div className="library-page bank-view page-enter">
        <div className="page-heading">
          <div>
            <h1>题库挑题</h1>
          </div>
        </div>
        <EmptyLibraryState />
      </div>
    );
  }

  return (
    <div className="library-page bank-view page-enter">
      <div className="page-heading">
        <div>
          <h1>题库挑题</h1>
        </div>
        <button
          type="button"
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
              type="button"
              className="search-clear-btn"
              onClick={() => onQuery('')}
              aria-label="清空搜索"
            >
              <X size={15} />
            </button>
          )}
        </div>
        <select
          aria-label="学科"
          value={subject}
          onChange={(e) => {
            const nextSubject = e.target.value;
            onSubject(nextSubject);
            setFilters({});
            setApplied({ subject: nextSubject, query });
            setOffset(0);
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
          type="button"
          className={'secondary' + (activeChips.length > 0 ? ' has-active-filters' : '')}
          aria-expanded={advanced}
          onClick={() => setAdvanced((v) => !v)}
        >
          <SlidersHorizontal size={17} />
          高级筛选
          {activeChips.length > 0 && (
            <span className="filter-count-badge" aria-label={`已选 ${activeChips.length} 项筛选`}>
              {activeChips.length}
            </span>
          )}
        </button>
      </div>
      {filterError && (
        <div className="warning inline-alert bank-filter-alert" role="alert">
          <span>筛选条件加载失败：{filterError}</span>
          <button
            type="button"
            className="secondary"
            onClick={() => setFilterAttempt((n) => n + 1)}
          >
            重试加载筛选条件
          </button>
        </div>
      )}
      {activeChips.length > 0 && (
        <div className="active-filter-chips" role="region" aria-label="已选筛选条件">
          {activeChips.map((chip) => (
            <span className="filter-chip" key={chip.id}>
              <span className="filter-chip-text">{chip.label}</span>
              <button
                type="button"
                className="chip-remove"
                aria-label={`移除筛选 ${chip.label}`}
                onClick={() => removeChip(chip.key, chip.value)}
              >
                <X size={13} />
              </button>
            </span>
          ))}
          <button type="button" className="text-button chips-clear-all" onClick={clearAllChips}>
            清除全部
          </button>
        </div>
      )}
      {advanced && (
        <section className="bank-advanced" aria-label="高级筛选条件">
          <div className="bank-filter-grid">
            <MultiFacetSelect
              label="卷别"
              options={paperTypeOptions}
              selected={selectedValues(filters, 'paperType')}
              onToggle={(val) => toggleFacet('paperType', val)}
              onClear={() => clearFacet('paperType')}
            />
            <MultiFacetSelect
              label="章节 · Chapter"
              options={topicOptions}
              selected={selectedValues(filters, 'topic')}
              onToggle={(val) => toggleFacet('topic', val)}
              onClear={() => clearFacet('topic')}
            />
            <MultiFacetSelect
              label="知识点 · Learning objective"
              options={tagOptions}
              selected={selectedValues(filters, 'tagId')}
              onToggle={(val) => {
                if (!subject && val.includes(':')) {
                  const idx = val.indexOf(':');
                  const code = val.slice(0, idx);
                  const id = val.slice(idx + 1);
                  if (code) {
                    onSubject(code);
                    setFilters(id ? { tagId: [id] } : {});
                    return;
                  }
                }
                toggleFacet('tagId', val);
              }}
              onClear={() => clearFacet('tagId')}
            />
            {rangeFields('年份', ['yearFrom', 'yearTo'], 1990, 2100)}
            {rangeFields('分值', ['marksMin', 'marksMax'], 0, 500)}
          </div>
          <details className="bank-source-filters">
            <summary>
              细化来源与排序{sourceFilterCount > 0 ? ` · ${sourceFilterCount} 项已选` : ''}
            </summary>
            <div className="bank-filter-grid">
              <MultiFacetSelect
                label="原始试卷"
                options={paperIdOptions}
                selected={selectedValues(filters, 'paperId')}
                onToggle={(val) => toggleFacet('paperId', val)}
                onClear={() => clearFacet('paperId')}
              />
              <MultiFacetSelect
                label="小节 · Section"
                options={subtopicOptions}
                selected={selectedValues(filters, 'subtopic')}
                onToggle={(val) => toggleFacet('subtopic', val)}
                onClear={() => clearFacet('subtopic')}
              />
              <label>
                考纲编号
                <input
                  value={scalarValue(filters, 'syllabusRef')}
                  onChange={(e) => field('syllabusRef', e.target.value)}
                  placeholder="如 2.1，包含下级考点"
                />
              </label>
              <MultiFacetSelect
                label="考季 · Season"
                options={seasonOptions}
                selected={selectedValues(filters, 'season')}
                onToggle={(val) => toggleFacet('season', val)}
                onClear={() => clearFacet('season')}
              />
              <MultiFacetSelect
                label="试卷组件 · Component"
                options={componentOptions}
                selected={selectedValues(filters, 'component')}
                onToggle={(val) => toggleFacet('component', val)}
                onClear={() => clearFacet('component')}
              />
              <MultiFacetSelect
                label="地区版本 · Variant"
                options={variantOptions}
                selected={selectedValues(filters, 'variant')}
                onToggle={(val) => toggleFacet('variant', val)}
                onClear={() => clearFacet('variant')}
              />
              <MultiFacetSelect
                label="来源类型"
                options={sourceTypeOptions}
                selected={selectedValues(filters, 'sourceType')}
                onToggle={(val) => toggleFacet('sourceType', val)}
                onClear={() => clearFacet('sourceType')}
              />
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
                    checked={scalarValue(filters, k) === 'true'}
                    onChange={(e) => field(k, e.target.checked ? 'true' : '')}
                  />
                  {label}
                </label>
              ))}
            </div>
          </details>
          <div className="bank-filter-checks">
            <button type="button" className="text-button" onClick={resetAllConditions}>
              清除全部条件
            </button>
          </div>
          <details className="bank-review-filter">
            <summary>包含待复核条目</summary>
            <label>
              <input
                type="checkbox"
                checked={scalarValue(filters, 'includePending') === 'true'}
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
            <div role="alert" className="warning inline-alert">
              <span>检索失败：{error}</span>
              <button
                type="button"
                className="secondary"
                onClick={() => setSearchAttempt((n) => n + 1)}
              >
                重试检索
              </button>
            </div>
          ) : !loading && !rows.length ? (
            <div className="empty">
              <p>没有匹配的题目</p>
              <button type="button" className="secondary" onClick={resetAllConditions}>
                重置筛选条件
              </button>
            </div>
          ) : (
            <div className="question-list">
              {rows.map((q) => (
                <BankQuestionItem
                  key={q.id}
                  question={q}
                  inBasket={basketIdSet.has(`${q.subject}\0${q.id}`)}
                  disabled={busy || !basketReady}
                  onOpen={onOpen}
                  onToggle={toggle}
                />
              ))}
            </div>
          )}
          <div className="pagination">
            <button
              type="button"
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
              type="button"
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
              </div>
              <button
                type="button"
                className="dialog-close-btn"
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
            {!basket.length && <p className="quiet">暂无已选题目</p>}
            <ol>
              {basket.map((q, i) => (
                <li key={q.id}>
                  <button
                    type="button"
                    className="text-button basket-open-question"
                    onClick={() => onOpen(q)}
                  >
                    <strong>{q.source}</strong>
                    <span>
                      第 {q.question_no} 题 · {q.marks} 分
                    </span>
                  </button>
                  <div>
                    <button
                      type="button"
                      className="text-button icon-action"
                      aria-label={'上移 ' + q.id}
                      disabled={i === 0 || busy || !basketReady}
                      onClick={() => move(i, -1)}
                    >
                      <ArrowUp size={14} />
                    </button>
                    <button
                      type="button"
                      className="text-button icon-action"
                      aria-label={'下移 ' + q.id}
                      disabled={i === basket.length - 1 || busy || !basketReady}
                      onClick={() => move(i, 1)}
                    >
                      <ArrowDown size={14} />
                    </button>
                    <button
                      type="button"
                      className="text-button destructive icon-action"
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
                value={effectiveFormat}
                disabled={busy || !basketReady || hasLegacyQuestions}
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
                disabled={!basket.length || busy || !basketReady || hasLegacyQuestions}
                onClick={() => void openInComposer()}
              >
                <FileText size={16} />
                在智能组卷中打开
              </button>
            </div>
            {hasLegacyQuestions && (
              <p className="quiet" role="note">
                包含未迁移旧题，将按完整原卷页导出 ZIP 包。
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
