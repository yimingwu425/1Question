// @vitest-environment jsdom
import React from 'react';
import { test, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/react';
import { BankView, type BankState } from './BankView';
import { request } from './api';
vi.mock('./api', async () => ({
  ...(await vi.importActual<typeof import('./api')>('./api')),
  request: vi.fn(),
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});
test('loads persisted selections and saves an added question without losing their order', async () => {
  const a = {
    id: '9702:1',
    subject: '9702',
    source: 'p',
    question_no: '31',
    title: 'Question 31',
    text: 'oil droplets from adjacent question',
    qp_pages: [14],
    kind: 'real' as const,
  };
  const b = { ...a, id: '9702:2', question_no: '32', title: 'Question 32' };
  let selected = [a];
  vi.mocked(request).mockImplementation(async (path, options) => {
    if (path.startsWith('/api/filter-options'))
      return {
        paperIds: ['p'],
        years: ['2025'],
        seasons: ['w'],
        components: ['12'],
        variants: ['2'],
        topics: [],
        subtopics: [],
        tags: [],
      } as never;
    if (path.startsWith('/api/questions?')) return { questions: [a, b], total: 2 } as never;
    if (path.startsWith('/api/basket?'))
      return { questions: path.endsWith('9702') ? selected : [] } as never;
    if (options?.method === 'PUT') {
      const ids = JSON.parse(options.body as string).ids;
      selected = ids.map((id: string) => [a, b].find((q) => q.id === id));
      return { saved: true } as never;
    }
    throw Error('unexpected endpoint');
  });
  const props = {
    subject: '9702',
    query: '',
    onSubject: vi.fn(),
    onQuery: vi.fn(),
    onOpen: vi.fn(),
  };
  const first = render(<BankView {...props} />);
  expect(await screen.findByText('Question 31')).toBeTruthy();
  expect(screen.queryByText(/oil droplets/)).toBeNull();
  await waitFor(() =>
    expect(
      (screen.getByRole('button', { name: '加入试卷篮 Question 32' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false),
  );
  fireEvent.click(screen.getByRole('button', { name: '加入试卷篮 Question 32' }));
  await waitFor(() => expect(selected.map((q) => q.id)).toEqual(['9702:1', '9702:2']));
  first.unmount();
  render(<BankView {...props} />);
  fireEvent.click(screen.getByRole('button', { name: /^试卷篮 / }));
  expect(await screen.findByText('2 道题 · 0 分')).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: '上移 9702:2' }));
  await waitFor(() => expect(selected.map((q) => q.id)).toEqual(['9702:2', '9702:1']));
});

test('review-quality controls are opt-in, under advanced filters, without a model selector', async () => {
  vi.mocked(request).mockImplementation(async (path) => {
    if (path.startsWith('/api/questions?')) return { questions: [], total: 0 } as never;
    return {} as never;
  });
  render(
    <BankView
      subject="9702"
      query="电路"
      onSubject={() => {}}
      onQuery={() => {}}
      onOpen={() => {}}
    />,
  );
  expect(screen.getByRole('textbox', { name: '双语考点检索' })).toBeTruthy();
  expect(screen.queryByText('包含待复核条目')).toBeNull();
  await waitFor(() =>
    expect(vi.mocked(request).mock.calls.some(([path]) => path.startsWith('/api/questions?'))).toBe(
      true,
    ),
  );
  expect(vi.mocked(request).mock.calls.some(([path]) => path.includes('includePending=true'))).toBe(
    false,
  );
  fireEvent.click(screen.getByRole('button', { name: '高级筛选' }));
  fireEvent.click(screen.getByText('包含待复核条目'));
  fireEvent.click(screen.getByRole('checkbox', { name: '在结果中显示待复核或低可信度的条目' }));
  await waitFor(() =>
    expect(
      vi.mocked(request).mock.calls.some(([path]) => path.includes('includePending=true')),
    ).toBe(true),
  );
  expect(screen.queryByText('标签可信度')).toBeNull();
});

test('common filters have five groups and provenance or sorting stays behind a closed disclosure', async () => {
  vi.mocked(request).mockImplementation(async (path) => {
    if (path.startsWith('/api/questions?')) return { questions: [], total: 0 } as never;
    if (path.startsWith('/api/filter-options'))
      return {
        paperIds: ['9702_s24_22'],
        seasons: ['s'],
        variants: ['22'],
        components: ['2'],
      } as never;
    return {} as never;
  });
  render(
    <BankView subject="9702" query="" onSubject={() => {}} onQuery={() => {}} onOpen={() => {}} />,
  );
  fireEvent.click(screen.getByRole('button', { name: '高级筛选' }));
  const advanced = screen.getByRole('region', { name: '高级筛选条件' });
  expect(advanced.querySelector('.bank-filter-grid')?.children).toHaveLength(5);
  expect(screen.getByRole('group', { name: '年份' })).toBeTruthy();
  expect(screen.getByRole('group', { name: '分值' })).toBeTruthy();
  const summary = screen.getByText('细化来源与排序');
  const disclosure = summary.closest('details');
  expect(disclosure?.open).toBe(false);
  fireEvent.change(screen.getByRole('spinbutton', { name: '起始年份' }), {
    target: { value: '2024' },
  });
  await waitFor(() =>
    expect(vi.mocked(request).mock.calls.some(([path]) => path.includes('yearFrom=2024'))).toBe(
      true,
    ),
  );
  fireEvent.click(summary);
  fireEvent.change(screen.getByRole('combobox', { name: '排序字段' }), {
    target: { value: 'marks' },
  });
  expect(disclosure?.open).toBe(true);
  expect(screen.getByText('细化来源与排序 · 1 项已选')).toBeTruthy();
});

test('basket load failure can be retried without a reload or lost saved picks', async () => {
  let fail = true;
  const q = {
    id: 'q',
    subject: '9702',
    source: 'p',
    title: 'Stored pick',
    question_no: '1',
    kind: 'real',
  };
  vi.mocked(request).mockImplementation(async (path) => {
    if (path.startsWith('/api/questions?')) return { questions: [q], total: 1 };
    if (path.startsWith('/api/basket?')) {
      if (fail) throw Error('读取失败');
      return { questions: path.endsWith('9702') ? [q] : [] };
    }
    return {};
  });
  render(
    <BankView subject="9702" query="" onSubject={vi.fn()} onQuery={vi.fn()} onOpen={vi.fn()} />,
  );
  const retry = await screen.findByRole('button', { name: '重试读取试卷篮' });
  expect(
    screen.getByRole<HTMLButtonElement>('button', { name: /加入试卷篮 Stored pick/ }).disabled,
  ).toBe(true);
  fail = false;
  fireEvent.click(retry);
  const remove = await screen.findByRole<HTMLButtonElement>('button', {
    name: /移出试卷篮 Stored pick/,
  });
  expect(remove.disabled).toBe(false);
  expect(screen.queryByText('读取失败')).toBeNull();
});

test('basket reload aborts failed siblings, disables stale controls, and aborts the retry on unmount', async () => {
  const module = await import('./subjectPacks');
  const { packFor } = module;
  let list = [packFor('9702')!, packFor('9708')!];
  const usePacks = vi.spyOn(module, 'usePacks').mockImplementation(() => list);
  const q = { id: 'q1', subject: '9702', source: 'p', question_no: '1', marks: 1 };
  let reload = false;
  let retry = false;
  const failedSiblings: AbortSignal[] = [];
  const activeRetry: AbortSignal[] = [];
  vi.mocked(request).mockImplementation(async (path, options) => {
    if (path.startsWith('/api/questions?')) return { questions: [], total: 0 };
    if (!path.startsWith('/api/basket?')) return {};
    const physics = path.endsWith('9702');
    if (!reload) return { questions: physics ? [q, { ...q, id: 'q2' }] : [] };
    if (!retry && physics) throw Error('重载失败');
    const signal = options?.signal!;
    (retry ? activeRetry : failedSiblings).push(signal);
    return new Promise((_, reject) => {
      signal.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')));
    });
  });
  const props = {
    subject: '9702',
    query: '',
    onSubject: vi.fn(),
    onQuery: vi.fn(),
    onOpen: vi.fn(),
  };
  try {
    const { rerender, unmount } = render(<BankView {...props} />);
    fireEvent.click(screen.getByRole('button', { name: /^试卷篮 / }));
    const controls = ['下移 q1', '上移 q2', '移除 q1'];
    await screen.findByRole('button', { name: controls[0] });
    for (const name of controls)
      expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(false);

    reload = true;
    list = [...list]; // refreshed pack catalog supersedes the initial list
    rerender(<BankView {...props} />);
    const retryButton = await screen.findByRole('button', { name: '重试读取试卷篮' });
    expect(failedSiblings.map((signal) => signal.aborted)).toEqual([true]);
    for (const name of controls)
      expect(screen.getByRole<HTMLButtonElement>('button', { name }).disabled).toBe(true);

    retry = true;
    fireEvent.click(retryButton);
    await waitFor(() =>
      expect(activeRetry.map((signal) => signal.aborted)).toEqual([false, false]),
    );
    unmount();
    expect(activeRetry.map((signal) => signal.aborted)).toEqual([true, true]);
    expect(vi.mocked(request).mock.calls.some(([, options]) => options?.method === 'PUT')).toBe(
      false,
    );
  } finally {
    usePacks.mockRestore();
  }
});

test('shows the first available syllabus label without hiding a modern topic', async () => {
  const variants = [
    { topics: ['现代标签'], legacy_metadata: { tags: [{ knowledge_point_cn: '隐藏旧标签' }] } },
    { legacy_metadata: { tags: [{ knowledge_point_cn: '旧知识点', topic_cn: '隐藏旧章节' }] } },
    { legacy_metadata: { tags: [{ topic_cn: '旧章节' }] } },
    { legacy_metadata: { tags: [{ syllabusRef: '3.1.2' }] } },
    { status: 'unclassified' },
    {},
  ];
  vi.mocked(request).mockImplementation(async (path) =>
    path.startsWith('/api/questions?')
      ? { questions: variants.map((v, i) => ({ id: String(i), subject: '9702', text: '', ...v })) }
      : {},
  );
  const { container } = render(
    <BankView subject="9702" query="" onSubject={vi.fn()} onQuery={vi.fn()} onOpen={vi.fn()} />,
  );
  await screen.findByText(/现代标签/);
  expect(
    [...container.querySelectorAll('.q-meta')].map((el) => el.textContent?.split(' · ').pop()),
  ).toEqual(['现代标签', '旧知识点', '旧章节', '3.1.2', '未标考纲', '待标注考点']);
});

test('multi-select facets serialize repeated query params, preserve BankState, and support persistent removable chips', async () => {
  vi.mocked(request).mockImplementation(async (path) => {
    if (path.startsWith('/api/filter-options'))
      return {
        paperIds: ['9702_s24_12', '9702_w24_22'],
        years: ['2024'],
        seasons: ['s', 'w', 'm'],
        components: ['12', '22'],
        variants: ['2'],
        topics: [
          { value: 'Work, energy and power', en: 'Work, energy and power', cn: '功和能' },
          {
            value: 'Forces, density and pressure',
            en: 'Forces, density and pressure',
            cn: '力与压强',
          },
        ],
        subtopics: [],
        tags: [],
      } as never;
    if (path.startsWith('/api/questions?')) return { questions: [], total: 0 } as never;
    if (path.startsWith('/api/basket?')) return { questions: [] } as never;
    return {} as never;
  });

  let savedState: BankState | undefined;
  const onSubject = vi.fn();
  const { unmount } = render(
    <BankView
      subject="9702"
      query=""
      onSubject={onSubject}
      onQuery={vi.fn()}
      onOpen={vi.fn()}
      onState={(s) => {
        savedState = s;
      }}
    />,
  );

  // Open advanced filters
  fireEvent.click(screen.getByRole('button', { name: '高级筛选' }));

  // Select two paper types
  const paperTrigger = screen.getByRole('button', { name: /卷别/ });
  fireEvent.click(paperTrigger);
  fireEvent.click(screen.getByRole('checkbox', { name: /Paper 1/ }));
  fireEvent.click(screen.getByRole('checkbox', { name: /Paper 2/ }));
  // Escape closes popover and returns focus to trigger
  fireEvent.keyDown(document, { key: 'Escape' });
  expect(screen.queryByRole('dialog', { name: '卷别' })).toBeNull();
  expect(document.activeElement).toBe(paperTrigger);

  // Select two topics (including comma in value)
  fireEvent.click(screen.getByRole('button', { name: /章节/ }));
  fireEvent.click(await screen.findByRole('checkbox', { name: /Work, energy and power/ }));
  fireEvent.click(screen.getByRole('checkbox', { name: /Forces, density and pressure/ }));
  fireEvent.keyDown(document, { key: 'Escape' });

  // Open provenance details and select two seasons
  fireEvent.click(screen.getByText('细化来源与排序'));
  fireEvent.click(screen.getByRole('button', { name: /考季/ }));
  fireEvent.click(screen.getByRole('checkbox', { name: 's' }));
  fireEvent.click(screen.getByRole('checkbox', { name: 'w' }));
  fireEvent.keyDown(document, { key: 'Escape' });

  // Wait for debounced /api/questions request with repeated query params
  await waitFor(() => {
    const qCalls = vi
      .mocked(request)
      .mock.calls.map(([p]) => p)
      .filter((p) => p.startsWith('/api/questions?'));
    const last = qCalls[qCalls.length - 1] || '';
    const params = new URLSearchParams(last.split('?')[1]);
    expect(params.getAll('paperType')).toEqual(['paper1', 'paper2']);
    expect(params.getAll('topic')).toEqual([
      'Work, energy and power',
      'Forces, density and pressure',
    ]);
    expect(params.getAll('season')).toEqual(['s', 'w']);
  });

  // Collapse advanced panel; badge and 6 chips must remain visible
  const toggleBtn = screen.getByRole('button', { name: /高级筛选/ });
  fireEvent.click(toggleBtn);
  expect(screen.queryByRole('region', { name: '高级筛选条件' })).toBeNull();
  expect(screen.getByLabelText('已选 6 项筛选').textContent).toBe('6');
  const chipStrip = screen.getByRole('region', { name: '已选筛选条件' });
  expect(chipStrip.querySelectorAll('.filter-chip')).toHaveLength(6);

  // Preserve BankState across navigation (unmount & remount with initialState)
  expect(savedState?.filters.topic).toEqual([
    'Work, energy and power',
    'Forces, density and pressure',
  ]);
  unmount();
  render(
    <BankView
      subject="9702"
      query=""
      onSubject={onSubject}
      onQuery={vi.fn()}
      onOpen={vi.fn()}
      initialState={savedState}
    />,
  );
  expect(screen.getByLabelText('已选 6 项筛选').textContent).toBe('6');

  // Remove a single season chip immediately without reopening advanced panel
  vi.mocked(request).mockClear();
  fireEvent.click(screen.getByRole('button', { name: '移除筛选 考季: w' }));
  expect(screen.queryByRole('region', { name: '高级筛选条件' })).toBeNull();
  expect(screen.getByLabelText('已选 5 项筛选').textContent).toBe('5');
  await waitFor(() => {
    const qCall = vi
      .mocked(request)
      .mock.calls.map(([p]) => p)
      .find((p) => p.startsWith('/api/questions?'));
    expect(qCall).toBeTruthy();
    const params = new URLSearchParams(qCall!.split('?')[1]);
    expect(params.getAll('season')).toEqual(['s']);
  });

  // Clear All removes every chip immediately without reopening advanced panel
  vi.mocked(request).mockClear();
  fireEvent.click(screen.getByRole('button', { name: '清除全部' }));
  expect(screen.queryByRole('region', { name: '已选筛选条件' })).toBeNull();
  expect(screen.queryByRole('region', { name: '高级筛选条件' })).toBeNull();
  await waitFor(() => {
    const qCall = vi
      .mocked(request)
      .mock.calls.map(([p]) => p)
      .find((p) => p.startsWith('/api/questions?'));
    expect(qCall).toBeTruthy();
    const params = new URLSearchParams(qCall!.split('?')[1]);
    expect(params.getAll('topic')).toEqual([]);
    expect(params.getAll('season')).toEqual([]);
    expect(params.getAll('paperType')).toEqual([]);
  });
});

test('switching subject resets multi-select facet selections', async () => {
  vi.mocked(request).mockImplementation(async (path) => {
    if (path.startsWith('/api/filter-options'))
      return {
        paperIds: [],
        years: [],
        seasons: ['s'],
        components: [],
        variants: [],
        topics: [{ value: 'Kinematics', en: 'Kinematics', cn: '运动学' }],
        subtopics: [],
        tags: [],
      } as never;
    if (path.startsWith('/api/questions?')) return { questions: [], total: 0 } as never;
    return {} as never;
  });
  const onSubject = vi.fn();
  render(
    <BankView subject="9702" query="" onSubject={onSubject} onQuery={vi.fn()} onOpen={vi.fn()} />,
  );
  fireEvent.click(screen.getByRole('button', { name: '高级筛选' }));
  fireEvent.click(screen.getByRole('button', { name: /章节/ }));
  fireEvent.click(await screen.findByRole('checkbox', { name: /Kinematics/ }));
  expect(screen.getByLabelText('已选 1 项筛选').textContent).toBe('1');

  fireEvent.change(screen.getByRole('combobox', { name: '学科' }), { target: { value: '9708' } });
  expect(onSubject).toHaveBeenCalledWith('9708');
  expect(screen.queryByRole('region', { name: '已选筛选条件' })).toBeNull();
});
