import { useEffect, useId, useRef, useState } from 'react';
import { ArrowUpRight, CheckCircle2, FolderOpen, PackagePlus, Trash2, Upload } from 'lucide-react';
import { request, type LibrarySummary, type ScannedPaper } from './api';
import { usePacks } from './subjectPacks';

type Manifest = {
  pack_id: string;
  subject: string;
  schema_version: number;
  created_at: string;
  source_mode: 'embedded' | 'external_ref';
  question_count: number;
  installed_questions?: number;
};
type Preview = {
  manifest: Manifest;
  missing_sources: string[];
  conflicts: { id: string; pack_id: string }[];
  new_questions: number;
  updated_questions: number;
  can_import: boolean;
};
type ImportResult = { new_questions: number; updated_questions: number };
const sourcePattern = /^\d{4}_[msw]\d{2}_(?:(?:qp|ms)_\d{2}|gt|er)\.pdf$/i;

// These byte counts mirror qpack::read_upload; the core still validates every request.
const MiB = 1024 * 1024;
const packLimit = 96 * MiB;
const pdfLimit = 25 * MiB;
const uploadLimit = 240 * MiB;

function form(pack: File | null, originals: File[]) {
  const bytes = (pack?.size ?? 0) + originals.reduce((sum, pdf) => sum + pdf.size, 0);
  if (bytes > uploadLimit) {
    const hint = pack ? '请使用更小的数据包。' : '请按年份或学科选择子文件夹。';
    throw new Error(`尚未上传：本次共 ${(bytes / MiB).toFixed(2)} MiB，超过 240 MiB 上限。${hint}`);
  }
  if (pack && pack.size > packLimit) throw new Error('尚未上传：单个 .1qpack 上限为 96 MiB。');
  const seen = new Set<string>();
  for (const pdf of originals) {
    if (pdf.size > pdfLimit) throw new Error(`尚未上传：${pdf.name} 超过单份 PDF 的 25 MiB 上限。`);
    const name = pdf.name.toLowerCase();
    if (seen.has(name)) throw new Error(`存在多份同名原件：${pdf.name}`);
    seen.add(name);
  }
  const body = new FormData();
  if (pack) body.append('pack', pack, pack.name);
  for (const pdf of originals) body.append('sources', pdf, pdf.name);
  return body;
}

function packPattern(pattern?: string) {
  if (!pattern) return sourcePattern;
  try {
    // Pack manifests use Rust regex syntax, including the leading (?i) flag.
    return new RegExp(pattern.replace(/^\(\?i\)/, ''), pattern.startsWith('(?i)') ? 'i' : '');
  } catch {
    return sourcePattern;
  }
}

// Directory readers return batches; only an empty batch means end of directory.
async function directoryFiles(root: FileSystemEntry): Promise<File[]> {
  const files: File[] = [];
  async function visit(entry: FileSystemEntry): Promise<void> {
    if (entry.isFile) {
      files.push(
        await new Promise<File>((resolve, reject) =>
          (entry as FileSystemFileEntry).file(resolve, reject),
        ),
      );
    } else if (entry.isDirectory) {
      const reader = (entry as FileSystemDirectoryEntry).createReader();
      for (;;) {
        const batch = await new Promise<FileSystemEntry[]>((resolve, reject) =>
          reader.readEntries(resolve, reject),
        );
        if (!batch.length) break;
        for (const child of batch) await visit(child);
      }
    }
  }
  await visit(root);
  return files;
}

function formatScannedPaper(paper: ScannedPaper) {
  if (paper.year && paper.season && paper.variant) {
    const yy = String(paper.year).slice(-2);
    return `${paper.year} ${paper.season}${yy} qp_${paper.variant} / ms_${paper.variant}`;
  }
  return paper.source || `${paper.subject} 本地原卷`;
}

export function PacksView({ onChange }: { onChange: () => void }) {
  const packs = usePacks();
  const [installed, setInstalled] = useState<Manifest[]>([]);
  const [scannedPapers, setScannedPapers] = useState<ScannedPaper[]>([]);
  const [file, setFile] = useState<File | null>(null);
  const [originals, setOriginals] = useState<File[]>([]);
  const [plan, setPlan] = useState<Preview | null>(null);
  const [status, setStatus] = useState('');
  const [statusActions, setStatusActions] = useState(false);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const busyLock = useRef(false);
  const dragDepth = useRef(0);
  const scanLimitHint = useId();
  const externalLimitHint = useId();
  const picker = useRef<HTMLInputElement>(null);
  const externalPicker = useRef<HTMLInputElement>(null);
  const folderPicker = useRef<HTMLInputElement>(null);
  async function reload() {
    const [result, summary] = await Promise.all([
      request<{ packs: Manifest[] }>('/api/qpacks'),
      request<LibrarySummary>('/api/library-summary').catch(() => null),
    ]);
    setInstalled(result.packs || []);
    setScannedPapers(Array.isArray(summary?.scanned_papers) ? summary.scanned_papers : []);
  }
  useEffect(() => {
    void reload().catch((error) => setError(error.message));
  }, []);
  async function action(task: () => Promise<void>) {
    if (busyLock.current) return;
    busyLock.current = true;
    setBusy(true);
    setError('');
    setStatus('');
    setStatusActions(false);
    setWarnings([]);
    try {
      await task();
    } catch (error) {
      setError((error as Error).message);
    } finally {
      setBusy(false);
      busyLock.current = false;
    }
  }
  function select(pack: File, originals: File[] = [], skipped: string[] = []) {
    if (busyLock.current) return;
    if (!/\.1qpack$/i.test(pack.name)) {
      setError('请选择 .1qpack 文件');
      return;
    }
    // Retry of the same external pack preserves its validated selection; a different
    // pack must not leave the old import button active if its preview fails.
    if (pack !== file) {
      setFile(null);
      setOriginals([]);
      setPlan(null);
    }
    void action(async () => {
      setWarnings(skipped);
      const next = await request<Preview>('/api/qpacks/preview', {
        method: 'POST',
        body: form(pack, originals),
      });
      setFile(pack);
      setOriginals(originals);
      setPlan(next);
    });
  }
  function matchExternalFiles(files: File[]) {
    if (!file || plan?.manifest.source_mode !== 'external_ref' || busyLock.current) return;
    const expected = new Set(plan.missing_sources.map((name) => name.toLowerCase()));
    const { accepted: matches, skipped } = partition(files, (name) =>
      expected.has(name.toLowerCase()),
    );
    if (!matches.length) {
      setWarnings(skipped);
      setError('所选文件夹没有匹配待补齐清单的原件。');
      return;
    }
    select(file, [...originals, ...matches], skipped);
  }
  function importPack() {
    if (!file || !plan?.can_import) return;
    void action(async () => {
      const r = await request<ImportResult>('/api/qpacks/import', {
        method: 'POST',
        body: form(file, originals),
      });
      setPlan(null);
      setFile(null);
      setOriginals([]);
      setStatus(`成功入库 ${r.new_questions} 道新题（覆盖 ${r.updated_questions} 道旧题）。`);
      setStatusActions(true);
      onChange();
      await reload();
    });
  }
  function partition(files: File[], matches: (name: string) => boolean) {
    const accepted: File[] = [],
      skipped: string[] = [];
    for (const file of files) {
      const reason = !matches(file.name)
        ? '文件名不匹配'
        : file.size > pdfLimit
          ? '超过 25 MiB'
          : '';
      if (reason) skipped.push(`已跳过 ${file.webkitRelativePath || file.name}（${reason}）`);
      else accepted.push(file);
    }
    return { accepted, skipped };
  }
  function scanFolder(selection: File[] | FileSystemEntry) {
    void action(async () => {
      const patterns = packs.map((pack) => packPattern(pack.filenameRegex));
      if (!patterns.length) patterns.push(sourcePattern);
      const { accepted: files, skipped } = partition(
        Array.isArray(selection) ? selection : await directoryFiles(selection),
        (name) =>
          /\.pdf$/i.test(name) &&
          (patterns.some((pattern) => pattern.test(name)) ||
            (sourcePattern.test(name) && /_(gt|er)\.pdf$/i.test(name))),
      );
      setWarnings(skipped);
      if (!files.length) throw new Error('所选文件夹没有可扫描的原卷。');
      const r = await request<{
        new_questions: number;
        indexed_papers: number;
        warnings: string[];
      }>('/api/folder-scan', { method: 'POST', body: form(null, files) });
      setStatus(
        `扫描 ${r.indexed_papers} 套原卷，新增 ${r.new_questions} 道题。未标考纲，可按年份和卷别组卷。`,
      );
      setStatusActions(true);
      if (r.warnings?.length) setWarnings([...skipped, ...r.warnings]);
      onChange();
      await reload();
    });
  }
  useEffect(() => {
    const url = new URL(location.href);
    const key = url.searchParams.get('open_qpack');
    if (!key || !/^[a-f0-9]{32}$/.test(key)) return;
    const abort = new AbortController();
    fetch('/api/qpacks/incoming/' + key, { signal: abort.signal })
      .then((response) => {
        if (!response.ok) throw new Error('打开的文件已失效，请重新选择数据包。');
        return response.blob();
      })
      .then((blob) => {
        if (abort.signal.aborted) return;
        url.searchParams.delete('open_qpack');
        history.replaceState(null, '', url);
        select(new File([blob], 'opened.1qpack'));
      })
      .catch((error) => {
        if (!abort.signal.aborted) setError(error.message);
      });
    return () => abort.abort();
  }, []);
  const directory = { webkitdirectory: '', directory: '' };
  return (
    <section
      className="library-view qpack-drop"
      onDragEnter={(e) => {
        e.preventDefault();
        dragDepth.current += 1;
        setDragging(true);
      }}
      onDragOver={(e) => {
        e.preventDefault();
        if (!dragging) setDragging(true);
      }}
      onDragLeave={(e) => {
        e.preventDefault();
        dragDepth.current = Math.max(0, dragDepth.current - 1);
        if (dragDepth.current === 0) setDragging(false);
      }}
      onDrop={(e) => {
        e.preventDefault();
        dragDepth.current = 0;
        setDragging(false);
        if (busyLock.current) return;
        const items = Array.from(e.dataTransfer.items || []).filter((item) => item.kind === 'file');
        if (items.length === 1) {
          const entry = items[0].webkitGetAsEntry?.();
          if (entry?.isDirectory) {
            scanFolder(entry);
            return;
          }
        }
        const dropped = Array.from(e.dataTransfer.files);
        if (items.length > 1 || dropped.length !== 1)
          setError('请每次拖入一个 .1qpack 文件或原卷文件夹。');
        else select(dropped[0]);
      }}
    >
      <header className="section-head">
        <div>
          <h1>数据包管理</h1>
        </div>
      </header>
      <section
        className={'packs-dropzone' + (dragging ? ' is-dragging' : '')}
        aria-label="导入数据包或原卷"
      >
        <div className="packs-dropzone-icon" aria-hidden="true">
          <Upload size={24} />
        </div>
        <p className="packs-dropzone-title">拖入 .1qpack 数据包或 1Paper 原卷文件夹</p>
        <div className="packs-actions">
          <button
            type="button"
            className="primary"
            disabled={busy}
            onClick={() => picker.current?.click()}
          >
            <PackagePlus size={16} /> 导入 .1qpack
          </button>
          <button
            type="button"
            className="secondary"
            disabled={busy}
            aria-describedby={scanLimitHint}
            onClick={() => folderPicker.current?.click()}
          >
            <FolderOpen size={16} /> 扫描本地文件夹
          </button>
        </div>
        <p id={scanLimitHint} className="packs-dropzone-hint">
          单次扫描上限 240 MiB，单份 PDF 上限 25 MiB。大目录请按年份或学科选择子文件夹。
        </p>
      </section>
      <input
        hidden
        type="file"
        accept=".1qpack"
        ref={picker}
        onChange={(e) => {
          if (e.target.files?.[0]) select(e.target.files[0]);
          e.target.value = '';
        }}
      />
      <input
        hidden
        type="file"
        multiple
        {...directory}
        ref={folderPicker}
        onChange={(e) => {
          scanFolder(Array.from(e.target.files || []));
          e.target.value = '';
        }}
      />
      <input
        hidden
        type="file"
        multiple
        {...directory}
        ref={externalPicker}
        onChange={(e) => {
          matchExternalFiles(Array.from(e.target.files || []));
          e.target.value = '';
        }}
      />
      {busy && <p role="status">校验原件与题库数据…</p>}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {status && (
        <div className="packs-status-banner" role="status">
          <div className="packs-status-message">
            <CheckCircle2 size={18} aria-hidden="true" />
            <span>{status}</span>
          </div>
          {statusActions && (
            <div className="packs-status-actions">
              <a className="packs-status-link primary-link" href="#/bank">
                在题库中查看
              </a>
              <a className="packs-status-link" href="#/coverage">
                查看考纲分布
              </a>
            </div>
          )}
        </div>
      )}
      {!!warnings.length && (
        <div className="qpack-preview warning" role="status" aria-label="扫描与选件提示">
          <strong>处理提示</strong>
          <ul>
            {warnings.map((w, i) => (
              <li key={i}>{w}</li>
            ))}
          </ul>
        </div>
      )}
      {plan && (
        <section className="qpack-preview" aria-label="导入预览">
          <h2>{plan.manifest.pack_id}</h2>
          <p>
            {plan.manifest.subject} · {plan.manifest.question_count} 道题 · 新增{' '}
            {plan.new_questions} · 覆盖 {plan.updated_questions}
          </p>
          {!!plan.missing_sources.length && (
            <>
              <p>待匹配原件：{plan.missing_sources.join('、')}</p>
              <button
                disabled={busy}
                className="secondary"
                aria-describedby={externalLimitHint}
                onClick={() => externalPicker.current?.click()}
              >
                选择原卷文件夹
              </button>
              <p id={externalLimitHint} className="qpack-limit">
                只提交待匹配清单里的 PDF，可从多个子文件夹补齐。数据包与匹配原件合计上限 240 MiB。
              </p>
            </>
          )}
          {!!plan.conflicts.length && (
            <p>与已有数据包冲突：{plan.conflicts.map((c) => c.id).join('、')}</p>
          )}
          <button className="primary" disabled={busy || !plan.can_import} onClick={importPack}>
            确认导入
          </button>
        </section>
      )}
      <div className="packs-group">
        <h2>已扫描本地原卷</h2>
        {scannedPapers.length ? (
          <ul>
            {scannedPapers.map((paper) => (
              <li key={`${paper.subject}:${paper.source}`}>
                <div className="pack-item-main">
                  <span className="pack-code">{paper.subject}</span>
                  <div>
                    <strong>{formatScannedPaper(paper)}</strong>
                    <span className="pack-meta">{paper.question_count} 题</span>
                  </div>
                </div>
                <a className="text-button" href="#/bank">
                  <ArrowUpRight size={14} />
                  在题库中查看
                </a>
              </li>
            ))}
          </ul>
        ) : (
          <p className="quiet">还没有扫描本地原卷。</p>
        )}
      </div>
      <div className="packs-group">
        <h2>已安装学科</h2>
        <ul>
          {packs.map((pack) => (
            <li key={pack.id}>
              <div className="pack-item-main">
                <span className="pack-code">{pack.id}</span>
                <strong>{pack.nameCn}</strong>
              </div>
              <span className="pack-meta">v{pack.version ?? 1}</span>
            </li>
          ))}
        </ul>
      </div>
      <div className="packs-group">
        <h2>已导入数据包</h2>
        {installed.length ? (
          <ul>
            {installed.map((p) => (
              <li key={p.pack_id}>
                <div className="pack-item-main">
                  <span className="pack-code">{p.subject}</span>
                  <div>
                    <strong>{p.pack_id}</strong>
                    <span className="pack-meta">
                      {p.installed_questions ?? p.question_count} 题
                    </span>
                  </div>
                </div>
                <div className="compose-tabs">
                  <a className="text-button" href="#/bank">
                    <ArrowUpRight size={14} />
                    在题库中查看
                  </a>
                  <button
                    className="text-button destructive"
                    disabled={busy}
                    onClick={() => {
                      if (!window.confirm(`确认卸载数据包「${p.pack_id}」？`)) return;
                      void action(async () => {
                        await request('/api/qpacks/' + encodeURIComponent(p.pack_id), {
                          method: 'DELETE',
                        });
                        setPlan(null);
                        setStatus(`已卸载数据包：${p.pack_id}`);
                        onChange();
                        await reload();
                      });
                    }}
                  >
                    <Trash2 size={14} />
                    卸载数据包
                  </button>
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <p className="quiet">还没有导入数据包。</p>
        )}
      </div>
    </section>
  );
}
