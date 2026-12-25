import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from 'react';
import { ArrowRight, Download, Lock } from 'lucide-react';
import {
  EXPORT_FORMATS,
  exportActionLabel,
  exportFilename,
  formatError,
  request,
  type ExportFormat,
  type Question,
} from './api';
import {
  ComposerSyllabus,
  type ComposerSeed,
  type SyllabusTree,
  type WeightMode,
} from './ComposerSyllabus';
import { EmptyLibraryState } from './EmptyLibraryState';
import { ReplacementDrawer } from './ReplacementDrawer';
import {
  CompositionQuestionList,
  type CompositionEdit,
  type CompositionQuestion,
} from './CompositionQuestionList';
import { PrintPreview } from './PrintPreview';
import { usePacks, defaultSubject, packFor } from './subjectPacks';
import './composer.css';

export { CoverageView } from './CoverageView';

type Layout = {
  style: 'compact' | 'exam' | 'wide';
  subtitle: string;
  minutes: number | null;
  cover: boolean;
};
type HistoryEntry = {
  id: string;
  title: string;
  subject?: string;
  paperType?: string;
  mode?: string;
  createdAt?: string;
  actualMarks?: number;
  questionCount?: number;
};
export type Composition = HistoryEntry & {
  id: string;
  title: string;
  layout?: Layout;
  actualMarks: number;
  printedMarks: number;
  targetMarks: number;
  actualQuestions: number;
  exactTarget: boolean;
  downloadUrl: string;
  lockedQuestions?: number;
  lockedMarks?: number;
  warnings?: string[];
  buckets?: {
    key: string;
    label: string;
    targetMarks: number;
    selectedMarks: number;
    requestedShare: number;
  }[];
  questions: CompositionQuestion[];
};

const startYear = String(new Date().getFullYear() - 6);
const currentYear = String(new Date().getFullYear());
const defaultLayout: Layout = { style: 'exam', subtitle: '', cover: true, minutes: null };

// Rust str::trim uses Unicode White_Space, not ECMAScript trim (which also
// strips BOM but omits NEL). Preserve format characters such as ZWJ and BOM.
const trimHeader = (text: string) => text.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
const normalizeSubtitle = (text: string) => trimHeader(text.replace(/\p{Cc}/gu, ''));
function subtitleDraft(text: string) {
  const withoutControls = text.replace(/\p{Cc}/gu, '');
  const chars = Array.from(trimHeader(withoutControls));
  return chars.length > 100 ? chars.slice(0, 100).join('') : withoutControls;
}

export function ComposerView({
  onOpen,
  seed,
  initialComposition,
  onConsumeInitialComposition,
  visible = true,
  basketPending = false,
  basketRevision = 0,
  libraryCount,
}: {
  onOpen: (id: string, minutes?: number) => void;
  seed?: ComposerSeed;
  initialComposition?: Composition;
  onConsumeInitialComposition?: () => void;
  visible?: boolean;
  basketPending?: boolean;
  basketRevision?: number;
  libraryCount?: number | null;
}) {
  const packs = usePacks();
  const isEmptyLibrary = libraryCount === 0;
  const [subject, setSubject] = useState(() => seed?.subject || defaultSubject());
  const [paper, setPaper] = useState(seed?.paper || 'paper1');
  const [mode, setMode] = useState('assignment');
  const [target, setTarget] = useState('10');
  const [from, setFrom] = useState(seed?.from || startYear);
  const [to, setTo] = useState(seed?.to || currentYear);
  const [title, setTitle] = useState('');
  const [layout, setLayout] = useState(defaultLayout);
  // Keep the browser draft (including badInput) separate from the last valid layout.
  const [minutesDraft, setMinutesDraft] = useState({ text: '', invalid: false });
  const minutesInput = useRef<HTMLInputElement>(null);
  const minutesInvalid = minutesDraft.invalid;
  const invalidMinutes = () => minutesInvalid || minutesInput.current?.validity.valid === false;
  const selectionEpoch = useRef(0);
  const lastAutoSave = useRef('');
  const [keyword, setKeyword] = useState('');
  const [includeSpecimen, setIncludeSpecimen] = useState(false);
  const [includeReview, setIncludeReview] = useState(false);
  const [preventVariants, setPreventVariants] = useState(true);
  const [retain, setRetain] = useState(true);
  const [basket, setBasket] = useState<{
    subject: string;
    revision: number;
    questions: Question[];
  } | null>(null);
  const [basketError, setBasketError] = useState('');
  const [basketRetry, setBasketRetry] = useState(0);
  const [generatedBasketKey, setGeneratedBasketKey] = useState('[]');
  const composeForm = useRef<HTMLFormElement>(null);
  const [tree, setTree] = useState<SyllabusTree | null>(null);
  const [treeBusy, setTreeBusy] = useState(false);
  const [treeError, setTreeError] = useState('');
  const [picked, setPicked] = useState<string[]>(seed?.tagIds || []);
  const [weights, setWeights] = useState<Record<string, number>>({});
  const [weightMode, setWeightMode] = useState<WeightMode>('frequency');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [result, setResult] = useState<Composition | null>(null);
  const [tab, setTab] = useState<'list' | 'preview'>('list');
  const [exportFormat, setExportFormat] = useState<ExportFormat>('zip');
  const [exportBusy, setExportBusy] = useState(false);
  const [exportError, setExportError] = useState('');
  const [savedPath, setSavedPath] = useState('');
  const [editBusy, setEditBusy] = useState(false);
  const [undoPlans, setUndoPlans] = useState<Composition[]>([]);
  const undoPlan = undoPlans.at(-1);
  const [replacement, setReplacement] = useState<number | null>(null);

  const [historyOpen, setHistoryOpen] = useState(false);
  const [historyRows, setHistoryRows] = useState<HistoryEntry[]>([]);
  const [historyStatus, setHistoryStatus] = useState('');
  const recent = useRef(new Map<string, Composition>());
  useEffect(() => {
    if (!result) return;
    const snapshots = recent.current;
    snapshots.set(result.id, {
      ...result,
      subject: result.subject || subject,
      paperType: result.paperType || paper,
      mode: result.mode || mode,
    });
    if (snapshots.size > 30) snapshots.delete(snapshots.keys().next().value!);
  }, [result, subject, paper, mode]);
  useEffect(() => {
    if (!historyOpen || !visible) return;
    const ctrl = new AbortController();
    const local = [...recent.current.values()].reverse();
    setHistoryRows(local);
    setHistoryStatus('正在读取历史记录…');
    void request<{ compositions: HistoryEntry[] }>('/api/compositions', { signal: ctrl.signal })
      .then((data) => {
        if (ctrl.signal.aborted) return;
        const entries = Array.isArray(data) ? data : data?.compositions;
        if (!Array.isArray(entries)) throw new Error();
        const rows = entries.filter((entry: HistoryEntry) => entry?.id);
        setHistoryRows([...rows, ...local.filter((p) => !rows.some((row) => row.id === p.id))]);
        setHistoryStatus(rows.length || local.length ? '' : '还没有保存的组卷记录。');
      })
      .catch(() => {
        if (!ctrl.signal.aborted) setHistoryStatus('暂时读不到历史记录，仅显示本次打开过的方案。');
      });
    return () => ctrl.abort();
  }, [historyOpen, visible, result?.id]);

  async function reopen(entry: HistoryEntry, intent: 'list' | 'preview' | 'copy') {
    if (actionBusy) return;
    const epoch = ++selectionEpoch.current;
    setEditBusy(true);
    setError('');
    try {
      let plan = recent.current.get(entry.id);
      if (!plan) {
        plan = await request<Composition>('/api/compositions/' + encodeURIComponent(entry.id));
      }
      if (epoch !== selectionEpoch.current) return;
      if (!Array.isArray(plan?.questions)) throw new Error('历史方案缺少题目列表。');
      plan = { ...entry, ...plan, id: entry.id };
      if (intent === 'copy') {
        const copy = await request<Composition>(
          '/api/compositions/' + encodeURIComponent(entry.id),
          {
            method: 'PATCH',
            body: JSON.stringify({
              action: 'layout',
              title: Array.from(plan.title).slice(0, 116).join('') + '（副本）',
              layout: plan.layout || defaultLayout,
            }),
          },
        );
        plan = { ...plan, ...copy };
      }
      if (epoch !== selectionEpoch.current) return;
      clearSelectionResult();
      setPicked([]);
      setWeights({});
      if (plan.subject || entry.subject) setSubject((plan.subject || entry.subject)!);
      if (plan.paperType || entry.paperType) setPaper((plan.paperType || entry.paperType)!);
      setMode(plan.mode || entry.mode || 'assignment');
      setTarget(String(plan.targetMarks));
      setTitle(plan.title);
      const saved = plan.layout || defaultLayout;
      setLayout(saved);
      setMinutesDraft({ text: saved.minutes?.toString() || '', invalid: false });
      // History opens a saved snapshot, not a new selection from today's basket.
      setRetain(false);
      setGeneratedBasketKey('[]');
      setResult(plan);
      setTab(intent === 'preview' ? 'preview' : 'list');
      setHistoryOpen(false);
    } catch (e) {
      if (epoch === selectionEpoch.current)
        setError(e instanceof Error ? e.message : '打开历史方案失败。');
    } finally {
      if (epoch === selectionEpoch.current) setEditBusy(false);
    }
  }

  function updateMinutes(e: FormEvent<HTMLInputElement>) {
    const { value, validity } = e.currentTarget;
    setMinutesDraft({ text: value, invalid: !validity.valid });
    if (validity.valid)
      setLayout((old) => ({ ...old, minutes: value === '' ? null : Number(value) }));
  }

  function clearSelectionResult() {
    selectionEpoch.current++;
    lastAutoSave.current = '';
    setBusy(false);
    setEditBusy(false);
    setExportBusy(false);
    setTab('list');
    setResult(null);
    setError('');
    setExportError('');
    setSavedPath('');
    setUndoPlans([]);
    setReplacement(null);
    setMinutesDraft({ text: layout.minutes?.toString() ?? '', invalid: false });
  }

  // Invalidate before paint, so old promises cannot commit after the seed changes.
  useLayoutEffect(() => {
    clearSelectionResult();
    if (!seed) return;
    setSubject(seed.subject);
    setPaper(seed.paper || Object.keys(packFor(seed.subject)?.papers || {})[0] || 'paper1');
    setFrom(seed.from || startYear);
    setTo(seed.to || currentYear);
    setPicked(seed.tagIds);
    setWeights({});
    setWeightMode('frequency');
  }, [seed]);
  useLayoutEffect(() => {
    if (!initialComposition) return;
    clearSelectionResult();
    setPicked([]);
    setWeights({});
    if (initialComposition.subject) setSubject(initialComposition.subject);
    if (initialComposition.paperType) setPaper(initialComposition.paperType);
    setMode(initialComposition.mode || 'assignment');
    setTarget(String(initialComposition.targetMarks));
    setTitle(initialComposition.title);
    const saved = initialComposition.layout || defaultLayout;
    setLayout(saved);
    setMinutesDraft({ text: saved.minutes?.toString() || '', invalid: false });
    setRetain(false);
    setGeneratedBasketKey('[]');
    setResult(initialComposition);
    setTab('list');
    setHistoryOpen(false);
    onConsumeInitialComposition?.();
  }, [initialComposition, onConsumeInitialComposition]);
  useLayoutEffect(
    () => () => {
      selectionEpoch.current++;
    },
    [],
  );

  useEffect(() => {
    if (!visible || isEmptyLibrary) return;
    const ctrl = new AbortController();
    const params = new URLSearchParams({ subject });
    if (paper)
      params.set('paperType', paper.endsWith('dr') || paper.endsWith('essay') ? 'paper2' : paper);
    if (from) params.set('yearFrom', from);
    if (to) params.set('yearTo', to);
    setTreeBusy(true);
    setTreeError('');
    request<SyllabusTree>('/api/coverage?' + params, { signal: ctrl.signal })
      .then((data) => {
        if (!ctrl.signal.aborted && Array.isArray(data?.points) && Array.isArray(data?.chapters))
          setTree(data);
      })
      .catch((e) => {
        if (!ctrl.signal.aborted) setTreeError(e.message || '暂时无法读取考纲');
      })
      .finally(() => {
        if (!ctrl.signal.aborted) setTreeBusy(false);
      });
    return () => ctrl.abort();
  }, [visible, isEmptyLibrary, subject, paper, from, to]);

  useEffect(() => {
    // Recheck when entering the page, or when a Bank write finishes after navigation.
    setBasket(null);
    setBasketError('');
    if (!visible || basketPending || isEmptyLibrary) return;
    const ctrl = new AbortController();
    request<{ questions?: Question[] }>('/api/basket?subject=' + encodeURIComponent(subject), {
      signal: ctrl.signal,
    })
      .then((value) => {
        if (!ctrl.signal.aborted) {
          setBasket({
            subject,
            revision: basketRevision,
            questions: Array.isArray(value?.questions) ? value.questions : [],
          });
        }
      })
      .catch((e) => {
        if (!ctrl.signal.aborted) setBasketError(formatError(e, '暂时无法读取试卷篮'));
      });
    return () => ctrl.abort();
  }, [visible, isEmptyLibrary, subject, basketPending, basketRevision, basketRetry]);

  const basePaper = paper.endsWith('dr') || paper.endsWith('essay') ? 'paper2' : paper;
  const basketReady =
    visible && !basketPending && basket?.subject === subject && basket.revision === basketRevision;
  const basketBusy = !basketReady && !basketError;
  const selected = basketReady
    ? basket.questions.filter((q) => q.paper_type === basePaper && q.subject === subject)
    : [];
  const lockedQuestionIds = retain ? selected.map((q) => q.id) : [];
  const basketKey = JSON.stringify(lockedQuestionIds);
  const basketUnverified = retain && !basketReady;
  const basketStale = !!result && !basketUnverified && basketKey !== generatedBasketKey;
  const keptMarks = selected.reduce((n, q) => n + (q.marks || 0), 0);
  const rule = packFor(subject)?.papers[paper];
  const requestedMarks =
    mode === 'paper' && rule?.formatType !== 'mcq_omr'
      ? rule?.targetMarks || 30
      : Number(target) || rule?.targetMarks || 30;
  const estimatedMinutes = Math.max(1, Math.ceil((result?.actualMarks || requestedMarks) * 1.25));
  const openingMinutes =
    layout.minutes || (mode === 'paper' ? rule?.durationMinutes : undefined) || estimatedMinutes;
  const appliedLayout = result?.layout || defaultLayout;
  const normalizedTitle = trimHeader(title);
  const normalizedSubtitle = normalizeSubtitle(layout.subtitle);
  const layoutPayload = () => ({ ...layout, subtitle: normalizedSubtitle });
  const pendingLayout =
    !!result &&
    (appliedLayout.style !== layout.style ||
      appliedLayout.cover !== layout.cover ||
      appliedLayout.subtitle !== normalizedSubtitle ||
      appliedLayout.minutes !== layout.minutes ||
      (!!normalizedTitle && normalizedTitle !== result.title));
  const actionBusy = busy || editBusy || exportBusy;
  const exportBlocked = actionBusy || minutesInvalid || basketUnverified || basketStale;

  async function generate() {
    if (actionBusy || invalidMinutes() || basketUnverified) return;
    const epoch = selectionEpoch.current;
    setBusy(true);
    setError('');
    setExportError('');
    setSavedPath('');
    try {
      const next = await request<Composition>('/api/compositions', {
        method: 'POST',
        body: JSON.stringify({
          subject,
          paperType: paper,
          mode,
          ...(target ? { targetMarks: Number(target) } : {}),
          yearFrom: Number(from),
          yearTo: Number(to),
          title: normalizedTitle,
          keyword,
          includeSpecimen,
          includeReview,
          preventVariants,
          layout: layoutPayload(),
          syllabusTagIds: picked,
          weightMode,
          ...(weightMode === 'manual'
            ? { syllabusWeights: Object.fromEntries(picked.map((id) => [id, weights[id] ?? 50])) }
            : {}),
          lockedQuestionIds,
        }),
      });
      if (epoch !== selectionEpoch.current) return;
      setGeneratedBasketKey(basketKey);
      setResult(next);
      setUndoPlans([]);
      setReplacement(null);
      setTab('list');
    } catch (e) {
      if (epoch === selectionEpoch.current)
        setError(e instanceof Error ? e.message : '暂时无法组卷，请重试');
    } finally {
      if (epoch === selectionEpoch.current) setBusy(false);
    }
  }

  async function savedLayout(plan: Composition, epoch: number) {
    if (!pendingLayout) return plan;
    const saved = await request<Composition>('/api/compositions/' + plan.id, {
      method: 'PATCH',
      body: JSON.stringify({ action: 'layout', title: normalizedTitle, layout: layoutPayload() }),
    });
    if (epoch === selectionEpoch.current) setResult(saved);
    return saved;
  }

  async function showTab(next: 'list' | 'preview') {
    if (!result || actionBusy || (next === 'preview' && invalidMinutes())) return;
    if (next === 'list' || !pendingLayout) {
      setTab(next);
      return;
    }
    const epoch = selectionEpoch.current;
    setEditBusy(true);
    setExportError('');
    try {
      await savedLayout(result, epoch);
      if (epoch === selectionEpoch.current) setTab(next);
    } catch (e) {
      if (epoch === selectionEpoch.current)
        setExportError(e instanceof Error ? e.message : '排版更新失败，请重试');
    } finally {
      if (epoch === selectionEpoch.current) setEditBusy(false);
    }
  }

  // Typing a title or changing layout while looking at the print sheet produces a
  // new immutable render revision, once the user has stopped changing the form.
  useEffect(() => {
    if (tab !== 'preview' || !pendingLayout || !result) {
      lastAutoSave.current = '';
      return;
    }
    if (actionBusy || minutesInvalid) return;
    const key = JSON.stringify([result.id, layoutPayload(), normalizedTitle]);
    if (key === lastAutoSave.current) return;
    const epoch = selectionEpoch.current;
    const timer = window.setTimeout(() => {
      if (epoch !== selectionEpoch.current || invalidMinutes()) return;
      lastAutoSave.current = key;
      setEditBusy(true);
      setExportError('');
      void savedLayout(result, epoch)
        .catch((e) => {
          if (epoch === selectionEpoch.current)
            setExportError(e instanceof Error ? e.message : '排版更新失败，请重试');
        })
        .finally(() => {
          if (epoch === selectionEpoch.current) setEditBusy(false);
        });
    }, 320);
    return () => window.clearTimeout(timer);
  }, [tab, pendingLayout, result, layout, normalizedTitle, actionBusy, minutesInvalid]);

  async function editPlan(index: number, edit: CompositionEdit) {
    if (!result || actionBusy) return;
    const epoch = selectionEpoch.current;
    setEditBusy(true);
    setExportError('');
    setSavedPath('');
    try {
      const next = await request<Composition>('/api/compositions/' + result.id, {
        method: 'PATCH',
        body: JSON.stringify({ ...edit, index }),
      });
      if (epoch !== selectionEpoch.current) return;
      setUndoPlans((old) => [...old.slice(-19), result]);
      setResult(next);
      setReplacement(null);
    } catch (e) {
      if (epoch === selectionEpoch.current) {
        setExportError(e instanceof Error ? e.message : '选题调整失败，请重试');
        setReplacement(null);
      }
    } finally {
      if (epoch === selectionEpoch.current) setEditBusy(false);
    }
  }

  async function exportPlan(format: ExportFormat | 'folder') {
    if (!result || exportBlocked || invalidMinutes()) return;
    const epoch = selectionEpoch.current;
    setExportBusy(true);
    setExportError('');
    try {
      const plan = await savedLayout(result, epoch);
      if (epoch !== selectionEpoch.current) return;
      const saved = await request<{ id: string; path: string; url: string; format?: string }>(
        '/api/compositions/' + plan.id + '/export',
        { method: 'POST', body: JSON.stringify({ format }) },
      );
      if (epoch !== selectionEpoch.current) return;
      setSavedPath(saved.path);
      if (format === 'folder') {
        await request('/api/compositions/' + plan.id + '/open-folder', {
          method: 'POST',
          body: JSON.stringify({ exportId: saved.id }),
        });
      } else {
        const a = document.createElement('a');
        a.href = saved.url;
        a.download = exportFilename(format);
        a.click();
      }
    } catch (e) {
      if (epoch === selectionEpoch.current)
        setExportError(formatError(e, '导出失败，请调整选题后重试'));
    } finally {
      if (epoch === selectionEpoch.current) setExportBusy(false);
    }
  }

  if (isEmptyLibrary && !initialComposition && !result) {
    return (
      <div className="library-tools page-enter">
        <div className="page-heading">
          <div>
            <h1>智能组卷</h1>
          </div>
        </div>
        <EmptyLibraryState />
      </div>
    );
  }

  const hasOutput = !!(result || error);
  return (
    <div className={'library-tools page-enter ' + (hasOutput ? 'has-result' : 'idle')}>
      <div className="page-heading">
        <div>
          <h1>智能组卷</h1>
        </div>
      </div>
      <div className="compose-layout">
        <form
          className="compose-form"
          ref={composeForm}
          onSubmit={(e) => {
            e.preventDefault();
            void generate();
          }}
        >
          <fieldset className="composer-controls" disabled={actionBusy}>
            <div className="compose-pair">
              <label>
                学科
                <select
                  value={subject}
                  onChange={(e) => {
                    setSubject(e.target.value);
                    setPaper(Object.keys(packFor(e.target.value)?.papers || {})[0] || 'paper1');
                    setPicked([]);
                    setWeights({});
                    setTree(null);
                    clearSelectionResult();
                  }}
                >
                  {packs.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.nameCn} · {p.id}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                卷别
                <select
                  value={paper}
                  onChange={(e) => {
                    setPaper(e.target.value);
                    setTarget('');
                    clearSelectionResult();
                  }}
                >
                  {Object.entries(packFor(subject)?.papers || {}).map(([v, rule]) => (
                    <option key={v} value={v}>
                      {rule.label}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            <div className="compose-pair">
              <label>
                组卷方式
                <select
                  value={mode}
                  onChange={(e) => {
                    setMode(e.target.value);
                    setTarget(e.target.value === 'paper' ? '' : '10');
                    clearSelectionResult();
                  }}
                >
                  <option value="assignment">专题练习</option>
                  <option value="paper">模拟试卷</option>
                </select>
              </label>
              <label>
                目标分值
                <input
                  aria-label="目标分值"
                  type="number"
                  min="1"
                  max="300"
                  placeholder={String(rule?.targetMarks || 30)}
                  disabled={mode === 'paper' && rule?.formatType !== 'mcq_omr'}
                  value={target}
                  onChange={(e) => setTarget(e.target.value)}
                />
              </label>
            </div>
            <div className="compose-years">
              <label>
                起始年份
                <input
                  type="number"
                  min="1990"
                  max="2100"
                  value={from}
                  onChange={(e) => setFrom(e.target.value)}
                />
              </label>
              <label>
                截止年份
                <input
                  type="number"
                  min="1990"
                  max="2100"
                  value={to}
                  onChange={(e) => setTo(e.target.value)}
                />
              </label>
            </div>
            <section className="composer-basket" aria-label="试卷篮">
              <h3>试卷篮</h3>
              {basketError ? (
                <div className="warning" role="status">
                  <p>{basketError}</p>
                  <button
                    type="button"
                    className="secondary"
                    onClick={() => setBasketRetry((n) => n + 1)}
                  >
                    重试读取试卷篮
                  </button>
                </div>
              ) : basketBusy ? (
                <p>{basketPending ? '正在保存试卷篮…' : '正在读取已选题…'}</p>
              ) : selected.length ? (
                <>
                  <label className="syllabus-check">
                    <input
                      type="checkbox"
                      checked={retain}
                      onChange={(e) => setRetain(e.target.checked)}
                    />
                    保留已选 {selected.length} 道题（共 {keptMarks} 分），按权重补齐剩余{' '}
                    {Math.max(0, requestedMarks - keptMarks)} 分
                  </label>
                  <ul>
                    {selected.map((q) => (
                      <li key={q.id}>
                        <button
                          type="button"
                          className="text-button"
                          onClick={() => onOpen(q.id, openingMinutes)}
                        >
                          {q.title || `${q.source} · Q${q.question_no}`} · {q.marks || 0} 分
                        </button>
                      </li>
                    ))}
                  </ul>
                  {mode === 'paper' && (
                    <p>模拟试卷会把已选小题扩展为完整题组，最终分值以方案为准。</p>
                  )}
                </>
              ) : null}
              <label className="syllabus-check">
                <input
                  type="checkbox"
                  checked={preventVariants}
                  onChange={(e) => setPreventVariants(e.target.checked)}
                />
                变体防撞
              </label>
            </section>
            <ComposerSyllabus
              tree={tree}
              busy={treeBusy}
              error={treeError}
              picked={picked}
              onPick={setPicked}
              weights={weights}
              onWeights={setWeights}
              mode={weightMode}
              onMode={setWeightMode}
            />
            <details>
              <summary>更多筛选</summary>
              <label>
                题库关键词
                <input value={keyword} onChange={(e) => setKeyword(e.target.value)} />
              </label>
              <div className="compose-options">
                <label>
                  <input
                    type="checkbox"
                    checked={includeSpecimen}
                    onChange={(e) => setIncludeSpecimen(e.target.checked)}
                  />
                  包括样卷
                </label>
                <label>
                  <input
                    type="checkbox"
                    checked={includeReview}
                    onChange={(e) => setIncludeReview(e.target.checked)}
                  />
                  包括待复核题目
                </label>
              </div>
            </details>
            <button className="primary" type="submit" disabled={minutesInvalid || basketUnverified}>
              {busy ? '正在从真实题库选题…' : '生成选题方案'} <ArrowRight size={17} />
            </button>
          </fieldset>
        </form>
        {hasOutput && (
          <section className="compose-result">
            {error && (
              <div role="alert" className="compose-error error">
                <h2>组卷失败</h2>
                <p>{error}</p>
              </div>
            )}
            {result && (
              <>
                <div className="compose-result-top">
                  <h2>{result.title}</h2>
                  <p>
                    {result.actualQuestions} 题组 · 可作答 {result.actualMarks} 分 · 卷面{' '}
                    {result.printedMarks} 分
                  </p>
                  {!!result.lockedQuestions && (
                    <p>
                      <Lock size={14} /> {result.lockedQuestions} 道必考题 · {result.lockedMarks} 分
                    </p>
                  )}
                </div>
                {(basketUnverified || basketStale) && (
                  <div className="compose-basket-notice warning">
                    <p role="status">
                      {basketStale
                        ? '试卷篮已变更。右侧仍是上一版方案，重新生成后才能按最新试卷篮导出。'
                        : basketError
                          ? '试卷篮未核对成功。请重试读取后再导出。'
                          : '正在核对试卷篮，核对完成后才可导出。'}
                    </p>
                    {basketStale && (
                      <button
                        type="button"
                        className="secondary"
                        disabled={actionBusy}
                        onClick={() => composeForm.current?.requestSubmit()}
                      >
                        按最新试卷篮重新生成
                      </button>
                    )}
                  </div>
                )}
                {!result.exactTarget && (
                  <p className="warning">
                    目前与目标 {result.targetMarks}{' '}
                    分不完全一致。模拟卷需满足分值及选答规则后才能导出。
                  </p>
                )}
                {!!result.warnings?.length && (
                  <div className="compose-warnings warning">
                    {result.warnings.map((w, i) => (
                      <p key={i}>{w}</p>
                    ))}
                  </div>
                )}
                <fieldset className="compose-print-controls" disabled={exportBusy}>
                  <legend>印刷排版</legend>
                  <label>
                    试卷标题
                    <input
                      value={title}
                      maxLength={120}
                      placeholder={result.title}
                      onChange={(e) => setTitle(e.target.value)}
                    />
                  </label>
                  <label>
                    副标题 / 班级
                    <input
                      value={layout.subtitle}
                      onChange={(e) =>
                        setLayout({
                          ...layout,
                          subtitle: subtitleDraft(e.target.value),
                        })
                      }
                    />
                  </label>
                  <label>
                    整卷计时（分钟）
                    <input
                      ref={minutesInput}
                      type="number"
                      min={1}
                      max={480}
                      value={minutesDraft.text}
                      aria-invalid={minutesInvalid}
                      aria-describedby={minutesInvalid ? 'composer-minutes-error' : undefined}
                      placeholder={String(estimatedMinutes)}
                      // onChange can miss badInput transitions when both exposed values are ''.
                      onInput={updateMinutes}
                      onChange={updateMinutes}
                    />
                  </label>
                  {minutesInvalid && (
                    <span id="composer-minutes-error" role="alert">
                      请输入 1–480 之间的整数分钟数。
                    </span>
                  )}
                  <label>
                    版式
                    <select
                      value={layout.style}
                      onChange={(e) =>
                        setLayout({ ...layout, style: e.target.value as Layout['style'] })
                      }
                    >
                      <option value="compact">紧凑刷题版</option>
                      <option value="exam">标准答题版</option>
                      <option value="wide">错题留白版</option>
                    </select>
                  </label>
                  <label className="syllabus-check">
                    <input
                      type="checkbox"
                      checked={layout.cover}
                      onChange={(e) => setLayout({ ...layout, cover: e.target.checked })}
                    />
                    显示封面
                  </label>
                </fieldset>
                <div className="compose-tabs" aria-label="方案查看方式">
                  <button
                    type="button"
                    className="secondary"
                    aria-pressed={tab === 'list'}
                    onClick={() => void showTab('list')}
                  >
                    题目列表
                  </button>
                  <button
                    type="button"
                    className="secondary"
                    aria-pressed={tab === 'preview'}
                    disabled={actionBusy || minutesInvalid}
                    onClick={() => void showTab('preview')}
                  >
                    {tab === 'preview' && pendingLayout ? '更新打印预览' : '真实打印预览'}
                  </button>
                </div>
                {tab === 'preview' ? (
                  <PrintPreview key={result.id} compositionId={result.id} />
                ) : (
                  <>
                    {!!result.buckets?.length && (
                      <details className="compose-allocation">
                        <summary>查看考纲目标与实际分配</summary>
                        <table>
                          <thead>
                            <tr>
                              <th>章节／考点</th>
                              <th>目标</th>
                              <th>实际</th>
                            </tr>
                          </thead>
                          <tbody>
                            {result.buckets.map((b) => (
                              <tr key={b.key}>
                                <td>{b.label}</td>
                                <td>
                                  {b.targetMarks} 分 · {b.requestedShare}%
                                </td>
                                <td>{b.selectedMarks} 分</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </details>
                    )}
                    {undoPlan && (
                      <button
                        type="button"
                        className="text-button compose-undo"
                        disabled={actionBusy}
                        onClick={() => {
                          setResult(undoPlan);
                          setUndoPlans((old) => old.slice(0, -1));
                          setSavedPath('');
                          setExportError('');
                        }}
                      >
                        撤销上次选题调整
                      </button>
                    )}
                    <CompositionQuestionList
                      items={result.questions}
                      busy={actionBusy}
                      onEdit={(index, edit) => void editPlan(index, edit)}
                      onReplace={setReplacement}
                      onOpen={(id) => onOpen(id, openingMinutes)}
                    />
                  </>
                )}
                <div className="compose-export-actions">
                  <label className="compose-export-format">
                    <span>导出格式</span>
                    <select
                      aria-label="导出格式"
                      value={exportFormat}
                      disabled={exportBlocked}
                      onChange={(e) => setExportFormat(e.target.value as ExportFormat)}
                    >
                      {EXPORT_FORMATS.map((option) => (
                        <option key={option.value} value={option.value}>
                          {option.label}
                        </option>
                      ))}
                    </select>
                  </label>
                  <a
                    className="primary compose-download"
                    role="link"
                    href={
                      exportBlocked
                        ? undefined
                        : exportFormat === 'zip'
                          ? result.downloadUrl
                          : `${result.downloadUrl}?format=${exportFormat}`
                    }
                    download={exportFilename(exportFormat)}
                    aria-disabled={exportBlocked}
                    onClick={(e) => {
                      e.preventDefault();
                      void exportPlan(exportFormat);
                    }}
                  >
                    <Download size={17} />
                    {exportBusy ? '正在生成并保存…' : exportActionLabel(exportFormat)}
                  </a>
                  <button
                    className="secondary"
                    type="button"
                    disabled={exportBlocked}
                    onClick={() => void exportPlan('folder')}
                  >
                    导出并打开文件夹
                  </button>
                </div>
                {exportError && (
                  <p className="warning" role="alert">
                    {exportError}
                  </p>
                )}
                {!basketStale && !basketUnverified && savedPath && (
                  <p className="basket-saved" role="status">
                    已保存在本地：
                    <br />
                    {savedPath}
                  </p>
                )}
                {replacement !== null && (
                  <ReplacementDrawer
                    candidates={(result.questions[replacement]?.replacementCandidates || []).filter(
                      (r) => r.id,
                    )}
                    busy={editBusy}
                    onClose={() => setReplacement(null)}
                    onChoose={(replacementId) =>
                      void editPlan(replacement, { action: 'replace', replacementId })
                    }
                  />
                )}
              </>
            )}
          </section>
        )}
      </div>
      <details
        className="compose-allocation compose-history"
        open={historyOpen}
        onToggle={(e) => setHistoryOpen(e.currentTarget.open)}
      >
        <summary>历史组卷记录</summary>
        {historyStatus && (
          <p role="status" className="quiet">
            {historyStatus}
          </p>
        )}
        <div className="compose-question-list">
          {historyRows.map((entry) => (
            <article className="compose-question-row" key={entry.id}>
              <strong>{entry.title || entry.id}</strong>
              <small className="quiet">
                {[
                  entry.subject,
                  entry.paperType,
                  entry.actualMarks != null && `${entry.actualMarks} 分`,
                  entry.createdAt && new Date(entry.createdAt).toLocaleString('zh-CN'),
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </small>
              <div className="compose-tabs">
                <button
                  type="button"
                  className="secondary"
                  disabled={actionBusy}
                  onClick={() => void reopen(entry, 'list')}
                >
                  打开方案
                </button>
                <button
                  type="button"
                  className="text-button"
                  disabled={actionBusy}
                  onClick={() => void reopen(entry, 'copy')}
                >
                  复制并编辑
                </button>
                <button
                  type="button"
                  className="text-button"
                  disabled={actionBusy}
                  onClick={() => void reopen(entry, 'preview')}
                >
                  打印预览
                </button>
              </div>
            </article>
          ))}
        </div>
      </details>
    </div>
  );
}
