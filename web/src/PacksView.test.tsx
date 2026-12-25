// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { PacksView } from './PacksView';
import * as catalog from './subjectPacks';
import { request } from './api';

vi.mock('./api', async () => ({
  ...(await vi.importActual<typeof import('./api')>('./api')),
  request: vi.fn(),
}));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});
const calls = (path: string) => vi.mocked(request).mock.calls.filter(([url]) => url === path);
function file(name: string, mib: number) {
  // Simulated filesystem size: preflight never reads the file contents.
  return Object.defineProperty(new File(['fixture'], name), 'size', { value: mib * 1024 * 1024 });
}
const manifest = {
  pack_id: 'external-test',
  subject: '9702',
  schema_version: 1,
  source_mode: 'external_ref',
  question_count: 1,
};
const preview = (missing_sources: string[]) => ({
  manifest,
  missing_sources,
  conflicts: [],
  new_questions: 1,
  updated_questions: 0,
  can_import: !missing_sources.length,
});
function folderInputs(container: HTMLElement) {
  return Array.from(container.querySelectorAll('input[webkitdirectory]'));
}

test('shows the scan limit and rejects >240 MiB before upload but accepts exactly 240 MiB', async () => {
  const onChange = vi.fn();
  vi.mocked(request).mockImplementation(async (url) =>
    url === '/api/folder-scan'
      ? { indexed_papers: 1, new_questions: 2, warnings: [] }
      : { packs: [] },
  );
  const { container } = render(<PacksView onChange={onChange} />);
  await screen.findByText(/单次扫描上限 240 MiB/);
  const [scanner] = folderInputs(container);
  const originals = Array.from({ length: 10 }, (_, i) => file(`9702_s24_qp_${i + 20}.pdf`, 25));
  fireEvent.change(scanner, { target: { files: originals } });
  expect((await screen.findByRole('alert')).textContent).toMatch(
    /尚未上传.*250.00 MiB.*按年份或学科/,
  );
  expect(calls('/api/folder-scan')).toHaveLength(0);
  expect(onChange).not.toHaveBeenCalled();

  fireEvent.change(scanner, {
    target: { files: [...originals.slice(0, 9), file('9702_s24_ms_22.pdf', 15)] },
  });
  await screen.findByText(/扫描 1 套原卷，新增 2 道题/);
  expect(calls('/api/folder-scan')).toHaveLength(1);
  expect(onChange).toHaveBeenCalledTimes(1);
});

test('preflights the pack plus matching PDFs and keeps a valid external preview after rejecting an oversize selection', async () => {
  const names = Array.from({ length: 6 }, (_, i) => `9702_s24_qp_${i + 20}.pdf`);
  vi.mocked(request).mockImplementation(async (url) =>
    url === '/api/qpacks/preview' ? preview(names) : { packs: [] },
  );
  const { container } = render(<PacksView onChange={vi.fn()} />);
  const pack = container.querySelector('input[accept=".1qpack"]')!;
  fireEvent.change(pack, { target: { files: [file('external.1qpack', 91)] } });
  await screen.findByRole('heading', { name: 'external-test' });
  expect(screen.getByText(/合计上限 240 MiB/)).toBeTruthy();
  fireEvent.change(folderInputs(container)[1], {
    target: { files: names.map((name) => file(name, 25)) },
  });
  expect((await screen.findByRole('alert')).textContent).toMatch(
    /尚未上传.*241.00 MiB.*更小的数据包/,
  );
  expect(calls('/api/qpacks/preview')).toHaveLength(1);
  expect(screen.getByRole('heading', { name: 'external-test' })).toBeTruthy();
});

test('retains previously matched originals when selecting another external folder, and ignores unrelated PDFs', async () => {
  const names = ['9702_s24_qp_22.pdf', '9702_s24_ms_22.pdf'];
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url === '/api/qpacks/preview') {
      const sent = (options?.body as FormData).getAll('sources').map((f) => (f as File).name);
      return preview(names.filter((name) => !sent.includes(name)));
    }
    if (url === '/api/qpacks/import') return { new_questions: 1, updated_questions: 0 };
    return { packs: [] };
  });
  const { container } = render(<PacksView onChange={vi.fn()} />);
  fireEvent.change(container.querySelector('input[accept=".1qpack"]')!, {
    target: { files: [file('external.1qpack', 1)] },
  });
  await screen.findByRole('heading', { name: 'external-test' });
  const external = folderInputs(container)[1];
  fireEvent.change(external, {
    target: { files: [file(names[0], 1), file('9709_w24_qp_22.pdf', 400)] },
  });
  await screen.findByText(`待匹配原件：${names[1]}`);
  fireEvent.change(external, { target: { files: [file(names[1], 1)] } });
  const confirm = screen.getByRole<HTMLButtonElement>('button', { name: '确认导入' });
  await waitFor(() => expect(confirm.disabled).toBe(false));
  fireEvent.click(confirm);
  await screen.findByText(/成功入库 1 道新题/);
  const sent = (calls('/api/qpacks/import')[0][1]?.body as FormData).getAll('sources');
  expect(sent.map((f) => (f as File).name)).toEqual(names);
});

test('reports skipped names and server warnings without marking a successful scan as failed', async () => {
  vi.mocked(request).mockImplementation(async (url) =>
    url === '/api/folder-scan'
      ? { indexed_papers: 1, new_questions: 1, warnings: ['评分卷缺失'] }
      : { packs: [] },
  );
  const { container } = render(<PacksView onChange={vi.fn()} />);
  fireEvent.change(folderInputs(container)[0], {
    target: {
      files: [file('9702_s24_qp_22.pdf', 1), file('9702_s24_ms_22.pdf', 26), file('notes.txt', 1)],
    },
  });
  const notice = await screen.findByRole('status', { name: '扫描与选件提示' });
  await waitFor(() => expect(notice.textContent).toContain('评分卷缺失'));
  expect(notice.textContent).toMatch(/9702_s24_ms_22.pdf.*25 MiB/);
  expect(notice.textContent).toContain('notes.txt');
  expect(screen.queryByRole('alert')).toBeNull();
  expect((calls('/api/folder-scan')[0][1]?.body as FormData).getAll('sources')).toHaveLength(1);
});

test('requires in-page dialog confirmation before uninstall and refreshes the list', async () => {
  let installed = true;
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url === '/api/qpacks/external-test' && options?.method === 'DELETE') installed = false;
    return { packs: installed ? [manifest] : [] };
  });
  const confirm = vi.spyOn(window, 'confirm');
  try {
    render(<PacksView onChange={vi.fn()} />);
    const button = await screen.findByRole('button', { name: '卸载数据包' });
    expect(screen.getByRole('link', { name: '在题库中查看' }).getAttribute('href')).toBe('#/bank');
    fireEvent.click(button);
    expect(confirm).not.toHaveBeenCalled();
    const dialog = screen.getByRole('dialog');
    expect(dialog.textContent).toContain('external-test');
    expect(dialog.textContent).toContain('1 道题目');
    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(installed).toBe(true);

    fireEvent.click(button);
    fireEvent.click(screen.getByRole('button', { name: '确认卸载' }));
    await screen.findByText('还没有导入数据包。');
    expect(installed).toBe(false);
    expect(confirm).not.toHaveBeenCalled();
  } finally {
    confirm.mockRestore();
  }
});

test('uninstall confirmation dialog cancels on Escape and restores focus to trigger button', async () => {
  vi.mocked(request).mockResolvedValue({ packs: [manifest] });
  render(<PacksView onChange={vi.fn()} />);
  const button = await screen.findByRole('button', { name: '卸载数据包' });
  button.focus();
  fireEvent.click(button);
  const dialog = screen.getByRole('dialog');
  fireEvent(dialog, new Event('cancel', { cancelable: true }));
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(document.activeElement).toBe(button);
});

test('uses a pack filename rule with a Rust case flag and falls back for absent rules', async () => {
  const base = { id: 'custom', name: 'Custom', nameCn: '自定义', papers: {} };
  const packs = vi.spyOn(catalog, 'usePacks').mockReturnValue([
    { ...base, filenameRegex: '(?i)^example_[0-9]+\\.pdf$' },
    { ...base, id: 'legacy' },
  ]);
  try {
    vi.mocked(request).mockImplementation(async (url) =>
      url === '/api/folder-scan'
        ? { indexed_papers: 2, new_questions: 2, warnings: [] }
        : { packs: [] },
    );
    const { container } = render(<PacksView onChange={vi.fn()} />);
    fireEvent.change(folderInputs(container)[0], {
      target: {
        files: [file('EXAMPLE_7.PDF', 1), file('9702_s24_qp_22.pdf', 1), file('other.pdf', 1)],
      },
    });
    await screen.findByText(/扫描 2 套原卷/);
    const sent = (calls('/api/folder-scan')[0][1]?.body as FormData).getAll('sources');
    expect(sent.map((f) => (f as File).name)).toEqual(['EXAMPLE_7.PDF', '9702_s24_qp_22.pdf']);
  } finally {
    packs.mockRestore();
  }
});

test('scans nested 1Paper directories and drains every directory reader batch', async () => {
  vi.mocked(request).mockImplementation(async (url) =>
    url === '/api/folder-scan' ? { indexed_papers: 1, new_questions: 3 } : { packs: [] },
  );
  const leaf = (name: string) => ({
    isFile: true,
    file: (done: (value: File) => void) => done(file(name, 1)),
  });
  const dir = (name: string, ...batches: unknown[][]) => ({
    name,
    isDirectory: true,
    createReader: () => ({
      readEntries: (done: (value: unknown[]) => void) => done(batches.shift() ?? []),
    }),
  });
  const names = ['9702_s24_qp_22.pdf', '9702_s24_ms_22.pdf'];
  const root = dir(
    '1Question-导入包-9702',
    [dir('2024', [leaf(names[0])])],
    [leaf(names[1]), leaf('notes.txt')],
  );
  const { container } = render(<PacksView onChange={vi.fn()} />);
  fireEvent.drop(container.querySelector('.qpack-drop')!, {
    dataTransfer: { items: [{ kind: 'file', webkitGetAsEntry: () => root }], files: [] },
  });
  await screen.findByText(/扫描 1 套原卷，新增 3 道题/);
  const sent = (calls('/api/folder-scan')[0][1]?.body as FormData).getAll('sources');
  expect(sent.map((f) => (f as File).name)).toEqual(names);
  expect(screen.getByText(/已跳过 notes.txt/)).toBeTruthy();
});

test('reports a directory read failure without uploading a partial scan', async () => {
  vi.mocked(request).mockResolvedValue({ packs: [] });
  const { container } = render(<PacksView onChange={vi.fn()} />);
  const root = {
    isDirectory: true,
    createReader: () => ({
      readEntries: (_: unknown, fail: (error: Error) => void) => fail(new Error('目录读取失败')),
    }),
  };
  fireEvent.drop(container.querySelector('.qpack-drop')!, {
    dataTransfer: { items: [{ kind: 'file', webkitGetAsEntry: () => root }], files: [] },
  });
  expect((await screen.findByRole('alert')).textContent).toBe('目录读取失败');
  expect(calls('/api/folder-scan')).toHaveLength(0);
});

test('persists folder scan batches, sends X-Folder-Name, renders navigation links, and preserves ThemeControl', async () => {
  const persistedBatch = {
    id: 'scan-1',
    folder_name: '1Question-导入包-20261225-0320',
    subjects: ['9709'],
    paper_count: 4,
    question_count: 28,
    total_bytes: Math.round(18.4 * 1024 * 1024),
    years: [2024, 2025],
    scanned_at: '2026-12-25T03:20:00Z',
  };
  let scanned = false;
  vi.mocked(request).mockImplementation(async (url) => {
    if (url === '/api/folder-scan') {
      scanned = true;
      return {
        indexed_papers: 4,
        new_questions: 28,
        warnings: [],
        batch: persistedBatch,
      };
    }
    return { packs: [], scans: scanned ? [persistedBatch] : [] };
  });

  const onChange = vi.fn();
  const { container } = render(<PacksView onChange={onChange} />);
  expect(screen.getByRole('combobox', { name: '外观' })).toBeTruthy();

  const qp = Object.defineProperty(file('9709_s24_qp_12.pdf', 1), 'webkitRelativePath', {
    value: '1Question-导入包-20261225-0320/9709_s24_qp_12.pdf',
  });
  const ms = Object.defineProperty(file('9709_s24_ms_12.pdf', 1), 'webkitRelativePath', {
    value: '1Question-导入包-20261225-0320/9709_s24_ms_12.pdf',
  });
  fireEvent.change(folderInputs(container)[0], { target: { files: [qp, ms] } });

  await screen.findByText(/扫描 4 套原卷，新增 28 道题/);
  const scanCall = calls('/api/folder-scan')[0];
  expect((scanCall[1]?.headers as Record<string, string>)['X-Folder-Name']).toBe(
    encodeURIComponent('1Question-导入包-20261225-0320'),
  );
  expect(onChange).toHaveBeenCalledWith(28);
  expect(screen.getByRole('heading', { name: '已扫描本地原卷' })).toBeTruthy();
  expect(screen.getByText('1Question-导入包-20261225-0320')).toBeTruthy();
  expect(screen.getByText(/4 套 QP\/MS · 28 题 · 18.4 MiB/)).toBeTruthy();
  expect(
    screen
      .getAllByRole('link', { name: '在题库中查看' })
      .some((el) => el.getAttribute('href') === '#/bank'),
  ).toBe(true);
  expect(
    screen
      .getAllByRole('link', { name: '去智能组卷' })
      .some((el) => el.getAttribute('href') === '#/compose'),
  ).toBe(true);
});
