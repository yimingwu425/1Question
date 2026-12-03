// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { PacksView } from './PacksView';
import { request } from './api';

vi.mock('./api', () => ({ request: vi.fn() }));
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
