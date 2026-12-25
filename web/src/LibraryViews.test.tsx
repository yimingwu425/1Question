// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, test, vi } from 'vitest';
import { QuestionDialog } from './QuestionDialog';
import { CoverageView } from './CoverageView';
import { ReplacementDrawer } from './ReplacementDrawer';
import { request, type PdfRegion } from './api';
vi.mock('./api', async () => ({
  ...(await vi.importActual<typeof import('./api')>('./api')),
  request: vi.fn(),
}));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

test('dialog preserves region indices across pages and switches to region-only MS', () => {
  const region: PdfRegion = { page: 2, bbox: [1, 2, 30, 40], page_width: 100, page_height: 200 };
  const q = {
    id: 'q/1',
    subject: '9702',
    text: '',
    marks: 0,
    legacy_metadata: { tags: [{ syllabus_ref: '1.2' }] },
    qp_regions: [region, { ...region, page: 3 }],
    ms_regions: [region],
  };
  render(<QuestionDialog question={q} initialRole="qp" close={vi.fn()} />);
  expect(screen.getByText('0 分 · 1.2')).toBeTruthy();
  expect(screen.getAllByRole('img').map((el) => el.getAttribute('src'))).toEqual([
    '/api/questions/q%2F1/regions/qp/0',
    '/api/questions/q%2F1/regions/qp/1',
  ]);
  fireEvent.click(screen.getByRole('button', { name: /看评分标准/ }));
  expect(screen.getByRole('img').getAttribute('src')).toBe('/api/questions/q%2F1/regions/ms/0');
});

test('coverage refresh recovers from a failed request', async () => {
  vi.mocked(request)
    .mockRejectedValueOnce(new Error('网络中断'))
    .mockResolvedValueOnce({
      sample: { questions: 0, papers: 0, marks: 0 },
      chapters: [],
      points: [],
      unclassifiedQuestions: 0,
    });
  render(<CoverageView onFind={vi.fn()} />);
  expect((await screen.findByRole('alert')).textContent).toBe('网络中断');
  fireEvent.click(screen.getByRole('button', { name: '刷新统计' }));
  await screen.findByText('真题记录');
  expect(screen.queryByRole('alert')).toBeNull();
});

test('replacement selects only the candidate whose preview loaded', async () => {
  vi.mocked(request)
    .mockRejectedValueOnce(new Error('读取失败'))
    .mockResolvedValueOnce({ id: 'b', subject: '9702', text: '' });
  const choose = vi.fn();
  render(
    <ReplacementDrawer
      candidates={['a', 'b'].map((id) => ({ id, paperId: 'p', questionRef: id, marks: 1 }))}
      busy={false}
      onClose={vi.fn()}
      onChoose={choose}
    />,
  );
  await screen.findByRole('alert');
  const button = screen.getByRole<HTMLButtonElement>('button', { name: '使用这道替换题' });
  expect(button.disabled).toBe(true);
  fireEvent.change(screen.getByLabelText('候选替换题'), { target: { value: '1' } });
  await screen.findByRole('region', { name: '候选评分标准' });
  fireEvent.click(button);
  expect(choose).toHaveBeenCalledWith('b');
});

test('coverage inline retry button recovers from a failed request and EmptyLibraryState renders when libraryCount is 0', async () => {
  const emptyView = render(<CoverageView libraryCount={0} onFind={vi.fn()} />);
  expect(screen.getByRole('region', { name: '本地题库为空' })).toBeTruthy();
  emptyView.unmount();

  vi.mocked(request)
    .mockRejectedValueOnce(new Error('服务暂时不可用'))
    .mockResolvedValueOnce({
      sample: { questions: 0, papers: 0, marks: 0 },
      chapters: [],
      points: [],
      unclassifiedQuestions: 0,
    });
  render(<CoverageView libraryCount={10} onFind={vi.fn()} />);
  expect((await screen.findByRole('alert')).textContent).toBe('服务暂时不可用');
  fireEvent.click(screen.getByRole('button', { name: '重试加载' }));
  await screen.findByText('真题记录');
  expect(screen.getByText('当前筛选范围内没有匹配的真题记录')).toBeTruthy();
  expect(screen.getByRole('button', { name: '重置筛选条件' })).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
});

test('replacement drawer inline retry recovers the failed candidate preview', async () => {
  vi.mocked(request)
    .mockRejectedValueOnce(new Error('读取原卷超时'))
    .mockResolvedValueOnce({ id: 'a', subject: '9702', text: '' });
  const choose = vi.fn();
  render(
    <ReplacementDrawer
      candidates={[{ id: 'a', paperId: 'p', questionRef: '1', marks: 2 }]}
      busy={false}
      onClose={vi.fn()}
      onChoose={choose}
    />,
  );
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toContain('读取原卷超时');
  fireEvent.click(screen.getByRole('button', { name: '重试加载' }));
  await screen.findByRole('region', { name: '候选原题' });
  const confirm = screen.getByRole<HTMLButtonElement>('button', { name: '使用这道替换题' });
  expect(confirm.disabled).toBe(false);
  fireEvent.click(confirm);
  expect(choose).toHaveBeenCalledWith('a');
});
