// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { ErrorBoundary } from './ErrorBoundary';
import { App } from './AppShell';

vi.mock('./LibraryTools', () => ({
  ComposerView: ({ onOpen }: { onOpen: (id: string) => void }) => (
    <div>
      <h1>智能组卷</h1>
      <button type="button" onClick={() => onOpen('q-fail')}>
        打开示例题目
      </button>
    </div>
  ),
}));

afterEach(() => {
  cleanup();
  history.replaceState(null, '', '/');
  localStorage.clear();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test('ErrorBoundary catches render crashes, retries cleanly, and resets on resetKey change', () => {
  const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  let shouldCrash = true;
  function FlakyView() {
    if (shouldCrash) throw new Error('模拟渲染崩溃');
    return <div>恢复成功</div>;
  }
  const { rerender } = render(
    <ErrorBoundary resetKey="coverage" title="视图异常">
      <FlakyView />
    </ErrorBoundary>,
  );
  expect(screen.getByRole('alert').textContent).toContain('视图异常');
  expect(screen.getByRole('alert').textContent).toContain('模拟渲染崩溃');

  shouldCrash = false;
  fireEvent.click(screen.getByRole('button', { name: '重试' }));
  expect(screen.getByText('恢复成功')).toBeTruthy();

  shouldCrash = true;
  rerender(
    <ErrorBoundary resetKey="coverage" title="视图异常">
      <FlakyView />
    </ErrorBoundary>,
  );
  // Trigger crash again via fresh child remount and verify resetKey resets boundary
  const { rerender: rerenderReset } = render(
    <ErrorBoundary resetKey="page-a" title="视图异常">
      <FlakyView />
    </ErrorBoundary>,
  );
  expect(screen.getAllByRole('alert').length).toBeGreaterThan(0);
  shouldCrash = false;
  rerenderReset(
    <ErrorBoundary resetKey="page-b" title="视图异常">
      <FlakyView />
    </ErrorBoundary>,
  );
  expect(screen.getAllByText('恢复成功').length).toBeGreaterThan(0);
  consoleError.mockRestore();
});

test('AppShell shows dismissible pack-sync warning banner with working retry when /api/subjects fails', async () => {
  history.replaceState(null, '', '/#/packs');
  let failSubjects = true;
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === '/api/subjects') {
        if (failSubjects)
          return new Response(JSON.stringify({ error: '目录服务暂不可用' }), { status: 503 });
        return new Response(JSON.stringify({ subjects: [] }), { status: 200 });
      }
      return new Response(JSON.stringify({ packs: [] }), { status: 200 });
    }),
  );

  render(<App />);
  const banner = await screen.findByRole('status');
  expect(banner.textContent).toContain('学科目录同步失败');
  expect(banner.textContent).toContain('目录服务暂不可用');
  // Built-in packs remain usable in the UI
  expect(screen.getByRole('heading', { name: '数据包管理' })).toBeTruthy();

  failSubjects = false;
  fireEvent.click(screen.getByRole('button', { name: '重试同步' }));
  await waitFor(() => expect(screen.queryByText(/学科目录同步失败/)).toBeNull());
});

test('AppShell pack-sync warning banner can be dismissed', async () => {
  history.replaceState(null, '', '/#/packs');
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === '/api/subjects') return new Response('not-json', { status: 200 });
      return new Response(JSON.stringify({ packs: [] }), { status: 200 });
    }),
  );

  render(<App />);
  await screen.findByText(/学科目录同步失败/);
  fireEvent.click(screen.getByRole('button', { name: '忽略' }));
  expect(screen.queryByText(/学科目录同步失败/)).toBeNull();
});

test('AppShell isolates view crash while keeping navigation rail active and resets on route switch', async () => {
  const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  history.replaceState(null, '', '/#/coverage');
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === '/api/subjects') return new Response(JSON.stringify({ subjects: [] }));
      if (url.startsWith('/api/coverage')) {
        // Trigger a render error inside CoverageView by returning null sample
        return new Response(JSON.stringify({ sample: null, chapters: [], points: [] }));
      }
      return new Response(JSON.stringify({ packs: [] }));
    }),
  );

  render(<App />);
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toContain('考纲与分布视图暂时无法显示');
  expect(screen.getByRole('button', { name: '重试' })).toBeTruthy();

  // Navigation rail stays interactive and switching route clears the fallback
  fireEvent.click(screen.getByRole('button', { name: '数据包管理' }));
  await screen.findByRole('heading', { name: '数据包管理' });
  expect(screen.queryByText('考纲与分布视图暂时无法显示')).toBeNull();
  consoleError.mockRestore();
});

test('AppShell open(id) error supports retry, dismiss, and clears on hashchange', async () => {
  history.replaceState(null, '', '/#/compose');
  let failQuestion = true;
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === '/api/subjects') return new Response(JSON.stringify({ subjects: [] }));
      if (url === '/api/questions/q-fail') {
        if (failQuestion) {
          return new Response(
            JSON.stringify({
              error: '题目加载失败',
              code: 'INTERNAL_ERROR',
              retryable: true,
              hint: '请稍后重试',
            }),
            { status: 500 },
          );
        }
        return new Response(
          JSON.stringify({ id: 'q-fail', subject: '9702', title: '恢复的题目', text: '正文' }),
          { status: 200 },
        );
      }
      return new Response(JSON.stringify({ packs: [] }));
    }),
  );

  render(<App />);
  fireEvent.click(screen.getByRole('button', { name: '打开示例题目' }));
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toContain('题目加载失败');
  expect(alert.textContent).toContain('请稍后重试');

  // Dismiss works
  fireEvent.click(screen.getByRole('button', { name: '关闭' }));
  expect(screen.queryByRole('alert')).toBeNull();

  // Trigger again and verify hashchange clears it
  fireEvent.click(screen.getByRole('button', { name: '打开示例题目' }));
  await screen.findByRole('alert');
  fireEvent.click(screen.getByRole('button', { name: '数据包管理' }));
  await screen.findByRole('heading', { name: '数据包管理' });
  expect(screen.queryByRole('alert')).toBeNull();

  // Return to compose, fail once, then retry successfully
  fireEvent.click(screen.getByRole('button', { name: '智能组卷' }));
  fireEvent.click(await screen.findByRole('button', { name: '打开示例题目' }));
  await screen.findByRole('alert');
  failQuestion = false;
  fireEvent.click(screen.getByRole('button', { name: '重试打开' }));
  await screen.findByRole('heading', { name: '恢复的题目' });
  expect(screen.queryByRole('alert')).toBeNull();
});
