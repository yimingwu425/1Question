// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { request } from './api';
import { PrintPreview } from './PrintPreview';

vi.mock('./api', () => ({ request: vi.fn() }));
beforeEach(() => {
  vi.mocked(request).mockClear();
});
afterEach(cleanup);

test('switches student paper, mark scheme and summary while retaining each page', async () => {
  vi.mocked(request).mockImplementation(async (_url, options) => {
    const { document, pages } = JSON.parse(options?.body as string) as {
      document: 'student' | 'mark_scheme' | 'summary';
      pages: number[];
    };
    return {
      document,
      totalPages: { student: 3, mark_scheme: 2, summary: 1 }[document],
      pages: pages.map((page: number) => ({ page, url: `/preview/${document}/${page}` })),
    };
  });
  render(<PrintPreview compositionId="print-fixture" />);
  await screen.findByRole('img', { name: '学生试卷真实打印预览，第 1 页' });
  expect(
    vi.mocked(request).mock.calls.map(([, options]) => JSON.parse(options!.body as string)),
  ).toContainEqual({ document: 'student', pages: [2] });
  fireEvent.click(screen.getByRole('button', { name: '放大视图' }));
  expect(screen.getByRole('button', { name: '适应宽度' }).getAttribute('aria-pressed')).toBe(
    'true',
  );
  fireEvent.click(screen.getByRole('button', { name: '下一页' }));
  await screen.findByRole('img', { name: '学生试卷真实打印预览，第 2 页' });
  fireEvent.click(screen.getByRole('button', { name: '评分标准' }));
  const scheme = await screen.findByRole('img', { name: '评分标准真实打印预览，第 1 页' });
  expect(scheme.getAttribute('src')).toBe('/preview/mark_scheme/1');
  fireEvent.click(screen.getByRole('button', { name: '考纲分布统计' }));
  await screen.findByRole('img', { name: '考纲分布统计真实打印预览，第 1 页' });
  expect((screen.getByRole('button', { name: '下一页' }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole('button', { name: '学生试卷' }));
  const secondPage = await screen.findByRole('img', { name: '学生试卷真实打印预览，第 2 页' });
  expect(secondPage.getAttribute('src')).toBe('/preview/student/2');
  expect(vi.mocked(request)).toHaveBeenCalledTimes(6);
});
