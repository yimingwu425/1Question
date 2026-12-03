import { useEffect, useId, useRef, useState } from 'react';
import { FolderOpen, PackagePlus, Upload } from 'lucide-react';
import { request } from './api';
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

function sources(files: FileList | null) {
  return Array.from(files || []).filter((f) => sourcePattern.test(f.name));
}

export function PacksView({ onChange }: { onChange: () => void }) {
  const packs = usePacks();
  const [installed, setInstalled] = useState<Manifest[]>([]);
  const [file, setFile] = useState<File | null>(null);
  const [originals, setOriginals] = useState<File[]>([]);
  const [plan, setPlan] = useState<Preview | null>(null);
  const [status, setStatus] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const busyLock = useRef(false);
  const scanLimitHint = useId();
  const externalLimitHint = useId();
  const picker = useRef<HTMLInputElement>(null);
  const externalPicker = useRef<HTMLInputElement>(null);
  const folderPicker = useRef<HTMLInputElement>(null);
  async function reload() {
    const result = await request<{ packs: Manifest[] }>('/api/qpacks');
    setInstalled(result.packs || []);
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
    try {
      await task();
    } catch (error) {
      setError((error as Error).message);
    } finally {
      setBusy(false);
      busyLock.current = false;
    }
  }
  function select(pack: File, originals: File[] = []) {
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
    const matches = files.filter((pdf) => expected.has(pdf.name.toLowerCase()));
    if (!matches.length) {
      setError('所选文件夹没有匹配待补齐清单的原件。');
      return;
    }
    select(file, [...originals, ...matches]);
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
      onChange();
      await reload();
    });
  }
  function scanFolder(files: File[]) {
    void action(async () => {
      if (!files.length) throw new Error('所选文件夹没有可配对的 CAIE 原卷。');
      const r = await request<{
        new_questions: number;
        indexed_papers: number;
        warnings: string[];
      }>('/api/folder-scan', { method: 'POST', body: form(null, files) });
      setStatus(
        `扫描 ${r.indexed_papers} 套原卷，新增 ${r.new_questions} 道题。未标考纲，可按年份和卷别组卷。`,
      );
      if (r.warnings?.length) setError(r.warnings.join('；'));
      onChange();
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
    <section className="library-view">
      <header className="section-head">
        <div>
          <div className="eyebrow">DATA PACKS</div>
          <h1>数据包管理</h1>
        </div>
      </header>
      <div
        className="qpack-drop"
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          const dropped = Array.from(e.dataTransfer.files);
          if (dropped.length !== 1) setError('每次拖入一个 .1qpack 文件。');
          else select(dropped[0]);
        }}
      >
        <Upload size={20} aria-hidden="true" />
        <p>拖入一个 .1qpack，或选择文件导入。</p>
        <button className="primary" disabled={busy} onClick={() => picker.current?.click()}>
          <PackagePlus size={16} /> 导入 .1qpack 数据包
        </button>
        <button
          className="secondary"
          disabled={busy}
          aria-describedby={scanLimitHint}
          onClick={() => folderPicker.current?.click()}
        >
          <FolderOpen size={16} /> 快速扫描本地原卷文件夹
        </button>
        <p id={scanLimitHint} className="qpack-limit">
          单次扫描上限 240 MiB，单份 PDF 上限 25 MiB。大目录请按年份或学科选择子文件夹。
        </p>
      </div>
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
          scanFolder(sources(e.target.files));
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
          matchExternalFiles(sources(e.target.files));
          e.target.value = '';
        }}
      />
      {busy && <p role="status">校验原件与题库数据…</p>}
      {error && <p role="alert">{error}</p>}
      {status && <p role="status">{status}</p>}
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
      <h2>已安装学科</h2>
      <ul>
        {packs.map((pack) => (
          <li key={pack.id}>
            {pack.id} · {pack.nameCn} · v{pack.version ?? 1}
          </li>
        ))}
      </ul>
      <h2>已导入数据包</h2>
      {installed.length ? (
        <ul>
          {installed.map((p) => (
            <li key={p.pack_id}>
              {p.pack_id} · {p.subject} · v{p.schema_version} ·{' '}
              {p.installed_questions ?? p.question_count} 道题
            </li>
          ))}
        </ul>
      ) : (
        <p>还没有导入数据包。</p>
      )}
    </section>
  );
}
