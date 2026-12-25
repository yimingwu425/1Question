// @vitest-environment jsdom
import React from 'react';
import { afterEach, expect, test, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { CoverageView, ComposerView } from './LibraryTools';
import { request } from './api';
vi.mock('./api', async () => ({
  ...(await vi.importActual<typeof import('./api')>('./api')),
  request: vi.fn(),
}));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});
test('chapter ranking retains zero-coverage catalog points and opens the selected real topic', async () => {
  vi.mocked(request).mockResolvedValue({
    sample: { questions: 10, papers: 2, marks: 20, yearFirst: 2020, yearLast: 2026 },
    chapters: [
      {
        chapter: 1,
        title: 'Mechanics',
        pointCount: 2,
        seenPointCount: 1,
        questionCount: 10,
        marksTotal: 20,
        marksPct: 100,
      },
      {
        chapter: 2,
        title: 'Waves',
        pointCount: 1,
        seenPointCount: 0,
        questionCount: 0,
        marksTotal: 0,
        marksPct: 0,
      },
    ],
    points: [
      {
        tagId: 'A',
        syllabusRef: '1.1',
        chapter: 1,
        knowledgePointCn: '牛顿定律',
        questionCount: 10,
        marksTotal: 20,
        marksPct: 100,
      },
      {
        tagId: 'B',
        syllabusRef: '1.2',
        chapter: 1,
        knowledgePointCn: '能量守恒',
        questionCount: 0,
        marksTotal: 0,
        marksPct: 0,
      },
      {
        tagId: 'C',
        syllabusRef: '2.1',
        chapter: 2,
        knowledgePointCn: '波的叠加',
        questionCount: 0,
        marksTotal: 0,
        marksPct: 0,
      },
    ],
    unclassifiedQuestions: 0,
    basis: '按真实标签统计',
  });
  const onFind = vi.fn();
  render(<CoverageView onFind={onFind} />);
  const table = await screen.findByRole('table');
  expect(within(table).getAllByRole('row')).toHaveLength(4);
  fireEvent.click(screen.getByRole('button', { name: /^01/ }));
  expect(within(table).getAllByRole('row')).toHaveLength(3);
  expect(within(table).getByText('能量守恒')).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: '查看 牛顿定律 的真题' }));
  expect(onFind).toHaveBeenCalledWith('9702', '牛顿定律', 'A');
});
test('economics essay papers preserve answer and printed marks and keep the source download', async () => {
  const plan = {
    id: 'plan',
    title: '经济论述练习',
    actualQuestions: 4,
    actualMarks: 40,
    printedMarks: 80,
    targetMarks: 40,
    exactTarget: true,
    questions: [
      {
        id: '9708:42',
        paperId: '9708_m23_22',
        questionRef: '2(a)',
        marks: 20,
        members: 2,
        topic: '资源配置',
      },
    ],
    downloadUrl: '/api/compositions/plan/download',
  };
  vi.mocked(request).mockImplementation(async (url) => (url === '/api/compositions' ? plan : {}));
  const onOpen = vi.fn();
  render(<ComposerView onOpen={onOpen} />);
  fireEvent.change(screen.getByLabelText('学科'), { target: { value: '9708' } });
  fireEvent.change(screen.getByLabelText('卷别'), { target: { value: 'paper2essay' } });
  fireEvent.change(screen.getByLabelText('组卷方式'), { target: { value: 'paper' } });
  await waitFor(() =>
    expect(
      (screen.getByRole('button', { name: '生成选题方案' }) as HTMLButtonElement).disabled,
    ).toBe(false),
  );
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  expect(await screen.findByText('4 题组 · 可作答 40 分 · 卷面 80 分')).toBeTruthy();
  const [, options] = vi.mocked(request).mock.calls.find(([url]) => url === '/api/compositions')!;
  expect(JSON.parse(options!.body as string)).toMatchObject({
    subject: '9708',
    paperType: 'paper2essay',
    mode: 'paper',
  });
  expect(JSON.parse(options!.body as string).targetMarks).toBeUndefined();
  expect(screen.getByRole<HTMLSelectElement>('combobox', { name: '导出格式' }).value).toBe(
    'student_pdf',
  );
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '导出文件' }).disabled).toBe(false);
  fireEvent.click(screen.getByRole('button', { name: '打开组卷题目 9708_m23_22 2(a)' }));
  expect(onOpen).toHaveBeenCalledWith('9708:42', 120);
  fireEvent.change(screen.getByRole('spinbutton', { name: '整卷计时（分钟）' }), {
    target: { value: '75' },
  });
  fireEvent.click(screen.getByRole('button', { name: '打开组卷题目 9708_m23_22 2(a)' }));
  expect(onOpen).toHaveBeenLastCalledWith('9708:42', 75);
});
test('syllabus stays in natural chapter order while the independent ranking uses historical share', async () => {
  const c = (chapter: number, marks: number) => ({
    chapter,
    title: `Chapter ${chapter}`,
    titleEn: `Chapter ${chapter}`,
    titleCn: `第 ${chapter} 章`,
    pointCount: 1,
    seenPointCount: 1,
    questionCount: 1,
    marksTotal: marks,
    marksPct: marks,
  });
  vi.mocked(request).mockResolvedValue({
    sample: { questions: 3, papers: 2, marks: 100, yearFirst: 2020, yearLast: 2026 },
    chapters: [c(2, 60), c(11, 10), c(1, 30)],
    points: [],
    unclassifiedQuestions: 0,
    basis: '按真实标签统计',
  });
  render(<CoverageView onFind={vi.fn()} />);
  await screen.findByLabelText('独立历史排名');
  const cards = [...document.querySelectorAll('.chapter-card')].map((c) => c.textContent);
  expect(cards.map((c) => c?.slice(0, 2))).toEqual(['01', '02', '11']);
  const ranking = screen.getByLabelText('独立历史排名');
  expect(
    within(ranking)
      .getAllByRole('button')
      .slice(2)
      .map((b) => b.getAttribute('aria-label')),
  ).toEqual(['排名：Chapter 2', '排名：Chapter 1', '排名：Chapter 11']);
});

test('editing a generated selection retains the original plan for undo', async () => {
  const q = (id: string) => ({ id, paperId: 'paper', questionRef: id, marks: 1, members: 1 });
  const original = {
    id: 'original',
    title: 'Practice',
    actualQuestions: 2,
    actualMarks: 2,
    printedMarks: 2,
    targetMarks: 2,
    exactTarget: true,
    questions: [q('1'), q('2')],
    downloadUrl: '/api/compositions/original/download',
  };
  const changed = {
    ...original,
    id: 'revised',
    actualQuestions: 1,
    actualMarks: 1,
    printedMarks: 1,
    exactTarget: false,
    questions: [q('1')],
  };
  vi.mocked(request).mockImplementation(async (url) => {
    if (url === '/api/compositions') return original;
    if (url === '/api/compositions/original') return changed;
    return {};
  });
  render(<ComposerView onOpen={vi.fn()} />);
  await waitFor(() =>
    expect(
      (screen.getByRole('button', { name: '生成选题方案' }) as HTMLButtonElement).disabled,
    ).toBe(false),
  );
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  fireEvent.click(await screen.findByRole('button', { name: '移除组卷题目 paper 2' }));
  expect(await screen.findByText('1 题组 · 可作答 1 分 · 卷面 1 分')).toBeTruthy();
  const [, requestEdit] = vi
    .mocked(request)
    .mock.calls.find(([url]) => url === '/api/compositions/original')!;
  expect(JSON.parse(requestEdit!.body as string)).toEqual({
    action: 'remove',
    index: 1,
  });
  fireEvent.click(screen.getByRole('button', { name: '撤销上次选题调整' }));
  expect(screen.getByText('2 题组 · 可作答 2 分 · 卷面 2 分')).toBeTruthy();
});

test('locks two basket questions, submits three slider weights, previews replacements, and reorders', async () => {
  const tree = {
    chapters: [{ chapter: 1, title: '电路' }],
    points: [
      { tagId: 'A', syllabusRef: '1.1', chapter: 1, knowledgePointCn: '电流', marksTotal: 2 },
      { tagId: 'B', syllabusRef: '1.2', chapter: 1, knowledgePointCn: '电势', marksTotal: 3 },
      { tagId: 'C', syllabusRef: '1.3', chapter: 1, knowledgePointCn: '功率', marksTotal: 5 },
    ],
  };
  const basket = {
    questions: [
      { id: 'q1', subject: '9702', paper_type: 'paper1', title: '必考题一', marks: 8 },
      { id: 'q2', subject: '9702', paper_type: 'paper1', title: '必考题二', marks: 7 },
    ],
  };
  const q = (id: string, marks: number, locked = false) => ({
    id,
    paperId: 'source-paper',
    questionRef: id,
    marks,
    locked,
    members: 1,
  });
  const region = { page: 1, bbox: [0, 0, 300, 100], page_width: 612, page_height: 792 };
  const selection = {
    id: 'plan',
    title: '阶段测验',
    questions: [
      q('q1', 8, true),
      q('q2', 7, true),
      { ...q('q3', 35), replacementCandidates: [{ ...q('alt', 35), year: 2025 }] },
    ],
    actualMarks: 50,
    printedMarks: 50,
    targetMarks: 50,
    actualQuestions: 3,
    exactTarget: true,
    lockedQuestions: 2,
    lockedMarks: 15,
    downloadUrl: '/api/compositions/plan/download',
  };
  vi.mocked(request).mockImplementation(async (url) => {
    if (url.startsWith('/api/coverage?')) return tree;
    if (url.startsWith('/api/basket?')) return basket;
    if (url === '/api/compositions') return selection;
    if (url === '/api/compositions/plan')
      return {
        ...selection,
        id: 'moved',
        questions: [selection.questions[1], selection.questions[0], selection.questions[2]],
      };
    if (url === '/api/questions/alt')
      return {
        id: 'alt',
        subject: '9702',
        text: 'fixture',
        qp_regions: [region],
        ms_regions: [region],
      };
    return {};
  });
  render(<ComposerView onOpen={vi.fn()} />);
  const keep = await screen.findByRole('checkbox', { name: /保留已选 2 道题/ });
  expect((keep as HTMLInputElement).checked).toBe(true);
  fireEvent.change(screen.getByRole('spinbutton', { name: '目标分值' }), {
    target: { value: '50' },
  });
  fireEvent.click(await screen.findByText('1 · 电路'));
  fireEvent.click(screen.getByRole('checkbox', { name: '整个章节 · 1' }));
  fireEvent.change(screen.getByLabelText('权重配比'), { target: { value: 'manual' } });
  fireEvent.change(screen.getByRole('slider', { name: '1.1 电流 权重' }), {
    target: { value: '100' },
  });
  expect(screen.getByLabelText('1.1 归一化占比').textContent).toBe('50.0%');
  expect(screen.getByLabelText('1.2 归一化占比').textContent).toBe('25.0%');
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  await screen.findByText('3 题组 · 可作答 50 分 · 卷面 50 分');
  const data = JSON.parse(
    vi.mocked(request).mock.calls.find(([url]) => url === '/api/compositions')![1]!.body as string,
  );
  expect(data).toMatchObject({
    targetMarks: 50,
    preventVariants: true,
    lockedQuestionIds: ['q1', 'q2'],
    syllabusTagIds: ['A', 'B', 'C'],
    syllabusWeights: { A: 100, B: 50, C: 50 },
    weightMode: 'manual',
  });
  expect(data).not.toHaveProperty('ratioText');
  expect(data).not.toHaveProperty('sections');
  expect(screen.queryByRole('button', { name: '移除组卷题目 source-paper q1' })).toBeNull();
  expect(screen.getByRole('button', { name: '解除锁定 source-paper q1' })).toBeTruthy();
  expect(screen.getByRole('button', { name: '解除锁定并移除 source-paper q1' })).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: '换一题' }));
  const drawer = await screen.findByRole('dialog', { name: '同考点／同分值换题' });
  expect(
    (await within(drawer).findByRole('img', { name: '原题第 1 页指定区域' })).getAttribute('src'),
  ).toBe('/api/questions/alt/regions/qp/0');
  expect(
    (await within(drawer).findByRole('img', { name: '评分标准第 1 页指定区域' })).getAttribute(
      'src',
    ),
  ).toBe('/api/questions/alt/regions/ms/0');
  fireEvent.click(within(drawer).getByRole('button', { name: '关闭换题' }));
  fireEvent.click(screen.getByRole('button', { name: '上移第 2 题' }));
  await waitFor(() => {
    expect(screen.getAllByRole('heading', { name: /^source-paper/ })[0].textContent).toBe(
      'source-paper · q2',
    );
  });
  expect(
    JSON.parse(
      vi.mocked(request).mock.calls.find(([url]) => url === '/api/compositions/plan')![1]!
        .body as string,
    ),
  ).toEqual({ action: 'move', index: 1, delta: -1 });
});

test('print tab renders the immutable layout and updates in place after a setting changes', async () => {
  const plan = {
    id: 'plan',
    title: '试卷',
    actualQuestions: 1,
    actualMarks: 10,
    printedMarks: 10,
    targetMarks: 10,
    exactTarget: true,
    // Property ordering differs from the frontend defaults, as in the JSON response.
    layout: { cover: true, minutes: null, style: 'exam', subtitle: '' },
    questions: [{ id: 'q', paperId: 'source', questionRef: '1', marks: 10, members: 1 }],
    downloadUrl: '/api/compositions/plan/download',
  };
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url === '/api/compositions') return plan;
    if (url === '/api/compositions/plan') {
      return { ...plan, id: 'updated', layout: JSON.parse(options!.body as string).layout };
    }
    if (url.endsWith('/render-preview')) {
      return { totalPages: 2, pages: [{ page: 1, url: url + '/1.png' }] };
    }
    return {};
  });
  render(<ComposerView onOpen={vi.fn()} />);
  await waitFor(() =>
    expect(
      (screen.getByRole('button', { name: '生成选题方案' }) as HTMLButtonElement).disabled,
    ).toBe(false),
  );
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  fireEvent.click(await screen.findByRole('button', { name: '真实打印预览' }));
  const alt = '学生试卷真实打印预览，第 1 页';
  expect((await screen.findByRole('img', { name: alt })).getAttribute('src')).toBe(
    '/api/compositions/plan/render-preview/1.png',
  );
  expect(vi.mocked(request).mock.calls.some(([url]) => url === '/api/compositions/plan')).toBe(
    false,
  );
  fireEvent.change(screen.getByRole('combobox', { name: '版式' }), { target: { value: 'wide' } });
  await waitFor(() =>
    expect(screen.getByRole('img', { name: alt }).getAttribute('src')).toBe(
      '/api/compositions/updated/render-preview/1.png',
    ),
  );
  const [, options] = vi
    .mocked(request)
    .mock.calls.find(([url]) => url === '/api/compositions/plan')!;
  expect(JSON.parse(options!.body as string)).toMatchObject({
    action: 'layout',
    layout: { style: 'wide', cover: true, minutes: null },
  });
});

test('expands QP and MS in place and lazily loads each group member', async () => {
  const region = { page: 1, bbox: [30, 40, 360, 220], page_width: 612, page_height: 792 };
  const plan = {
    id: 'plan',
    title: '组卷预览',
    actualQuestions: 1,
    actualMarks: 10,
    printedMarks: 10,
    targetMarks: 10,
    exactTarget: true,
    downloadUrl: '/api/compositions/plan/download',
    questions: [
      {
        id: 'one',
        paperId: 'paper',
        questionRef: '1(a)',
        marks: 10,
        members: 2,
        previewQuestions: [
          { id: 'one', questionRef: '1(a)' },
          { id: 'two', questionRef: '1(b)' },
        ],
      },
    ],
  };
  vi.mocked(request).mockImplementation(async (url) => {
    if (url === '/api/compositions') return plan;
    if (url.startsWith('/api/questions/')) {
      return {
        id: url.split('/').at(-1),
        subject: '9702',
        text: 'fixture',
        qp_regions: [region],
        ms_regions: [region],
      };
    }
    return {};
  });
  const onOpen = vi.fn();
  render(<ComposerView onOpen={onOpen} />);
  await waitFor(() =>
    expect(
      (screen.getByRole('button', { name: '生成选题方案' }) as HTMLButtonElement).disabled,
    ).toBe(false),
  );
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  const open = await screen.findByRole('button', { name: '展开第 1 题 QP/MS 预览' });
  expect(open.getAttribute('aria-expanded')).toBe('false');
  const reads = () =>
    vi.mocked(request).mock.calls.filter(([url]) => url.startsWith('/api/questions/'));
  expect(reads()).toHaveLength(0);
  fireEvent.click(open);
  const preview = document.getElementById(open.getAttribute('aria-controls')!)!;
  const qp = await within(preview).findByRole('img', { name: '原题第 1 页指定区域' });
  expect(qp.getAttribute('src')).toBe('/api/questions/one/regions/qp/0');
  expect(
    within(preview).getByRole('img', { name: '评分标准第 1 页指定区域' }).getAttribute('src'),
  ).toBe('/api/questions/one/regions/ms/0');
  fireEvent.change(within(preview).getByLabelText('预览题组小题'), { target: { value: 'two' } });
  await waitFor(() =>
    expect(
      within(preview).getByRole('img', { name: '评分标准第 1 页指定区域' }).getAttribute('src'),
    ).toBe('/api/questions/two/regions/ms/0'),
  );
  fireEvent.click(screen.getByRole('button', { name: '收起第 1 题 QP/MS 预览' }));
  expect(preview.hidden).toBe(true);
  fireEvent.click(screen.getByRole('button', { name: '展开第 1 题 QP/MS 预览' }));
  expect(await within(preview).findByRole('img', { name: '评分标准第 1 页指定区域' })).toBeTruthy();
  expect(reads().map(([url]) => url)).toEqual(['/api/questions/one', '/api/questions/two']);
  expect(onOpen).not.toHaveBeenCalled();
});

test('unlocks and removes only in the current plan, and restores each predecessor on undo', async () => {
  const q1 = { id: 'q1', paperId: 'paper', questionRef: '1', marks: 7, members: 1, locked: true };
  const q2 = { id: 'q2', paperId: 'paper', questionRef: '2', marks: 5, members: 1, locked: false };
  const original = {
    id: 'original',
    title: '必考题试卷',
    actualQuestions: 2,
    actualMarks: 12,
    printedMarks: 12,
    targetMarks: 12,
    exactTarget: true,
    lockedQuestions: 1,
    lockedMarks: 7,
    questions: [q1, q2],
    downloadUrl: '/api/compositions/original/download',
  };
  const unlocked = {
    ...original,
    id: 'unlocked',
    lockedQuestions: 0,
    lockedMarks: 0,
    questions: [{ ...q1, locked: false }, q2],
  };
  const removed = {
    ...unlocked,
    id: 'removed',
    questions: [q2],
    actualQuestions: 1,
    actualMarks: 5,
    printedMarks: 5,
    exactTarget: false,
  };
  const edits: unknown[] = [];
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url === '/api/compositions') return original;
    if (url.startsWith('/api/basket?'))
      return {
        questions: [
          { id: 'q1', subject: '9702', paper_type: 'paper1', title: '试卷篮原题', marks: 7 },
        ],
      };
    if (options?.method === 'PATCH') {
      const edit = JSON.parse(options.body as string);
      edits.push(edit);
      return edit.action === 'unlock' ? unlocked : removed;
    }
    return {};
  });
  render(<ComposerView onOpen={vi.fn()} />);
  await screen.findByText('试卷篮原题 · 7 分');
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  fireEvent.click(await screen.findByRole('button', { name: '解除锁定并移除 paper 1' }));
  await screen.findByText('1 题组 · 可作答 5 分 · 卷面 5 分');
  expect(screen.queryByRole('heading', { name: 'paper · 1' })).toBeNull();
  // Undoing the atomic edit restores both membership and the original lock.
  const undo = () => fireEvent.click(screen.getByRole('button', { name: '撤销上次选题调整' }));
  undo();
  fireEvent.click(screen.getByRole('button', { name: '解除锁定 paper 1' }));
  fireEvent.click(await screen.findByRole('button', { name: '移除组卷题目 paper 1' }));
  await screen.findByText('1 题组 · 可作答 5 分 · 卷面 5 分');
  undo();
  expect(screen.getByRole('button', { name: '移除组卷题目 paper 1' })).toBeTruthy();
  undo();
  expect(screen.getByRole('button', { name: '解除锁定 paper 1' })).toBeTruthy();
  expect(screen.getByText('试卷篮原题 · 7 分')).toBeTruthy();
  expect(edits).toEqual([
    { action: 'unlock_remove', index: 0 },
    { action: 'unlock', index: 0 },
    { action: 'remove', index: 0 },
  ]);
  expect(
    vi
      .mocked(request)
      .mock.calls.some(([url, options]) => url.startsWith('/api/basket') && options?.method),
  ).toBe(false);
});

test('reentering composer checks basket IDs, labels the retained preview, and blocks stale exports until regeneration', async () => {
  const question = (id: string, paper_type = 'paper1') => ({
    id,
    title: id,
    marks: 1,
    subject: '9702',
    paper_type,
  });
  let basket = [question('原篮题')];
  const plan = (id: string) => ({
    id,
    title: `方案 ${id}`,
    actualQuestions: 1,
    actualMarks: 1,
    printedMarks: 1,
    targetMarks: 1,
    exactTarget: true,
    questions: [{ id, paperId: 'source', questionRef: '1', marks: 1, members: 1 }],
    downloadUrl: `/api/compositions/${id}/download`,
  });
  const submitted: string[][] = [];
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url.startsWith('/api/basket?')) return { questions: basket };
    if (url === '/api/compositions') {
      submitted.push(JSON.parse(options!.body as string).lockedQuestionIds);
      return plan(String(submitted.length));
    }
    if (url.endsWith('/render-preview')) {
      return { totalPages: 1, pages: [{ page: 1, url: '/first.png' }] };
    }
    return {};
  });
  const view = (visible: boolean, basketPending = false, basketRevision = 0) => (
    <ComposerView
      onOpen={vi.fn()}
      visible={visible}
      basketPending={basketPending}
      basketRevision={basketRevision}
    />
  );
  const { rerender } = render(view(true));
  await screen.findByRole('button', { name: /原篮题/ });
  fireEvent.click(screen.getByRole('button', { name: '生成选题方案' }));
  fireEvent.click(await screen.findByRole('button', { name: '真实打印预览' }));
  const preview = await screen.findByRole('img', { name: /学生试卷真实打印预览/ });
  const exportButton = () => screen.getByRole<HTMLButtonElement>('button', { name: '导出文件' });

  // An unrelated paper does not invalidate the active paper's selection.
  rerender(view(false));
  basket = [...basket, question('其他卷题', 'paper2')];
  rerender(view(true));
  await waitFor(() => expect(exportButton().disabled).toBe(false));
  expect(screen.queryByText(/试卷篮已变更/)).toBeNull();

  // Return while a Bank write is pending, then receive a new basket with the same count.
  rerender(view(false, true));
  rerender(view(true, true));
  expect(await screen.findByText(/正在核对试卷篮/)).toBeTruthy();
  expect(exportButton().disabled).toBe(true);
  basket = [question('新篮题')];
  rerender(view(true, false, 1));
  expect(await screen.findByText(/试卷篮已变更/)).toBeTruthy();
  expect(screen.getByRole('img', { name: /学生试卷真实打印预览/ })).toBe(preview);
  expect(exportButton().disabled).toBe(true);
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '导出并打开文件夹' }).disabled).toBe(
    true,
  );
  fireEvent.click(exportButton());
  expect(vi.mocked(request).mock.calls.some(([url]) => url.endsWith('/export'))).toBe(false);

  fireEvent.click(screen.getByRole('button', { name: '按最新试卷篮重新生成' }));
  await screen.findByRole('heading', { name: '方案 2' });
  expect(submitted).toEqual([['原篮题'], ['新篮题']]);
  expect(screen.queryByText(/试卷篮已变更/)).toBeNull();
  expect(exportButton().disabled).toBe(false);

  rerender(view(false, false, 1));
  basket = [];
  rerender(view(true, false, 2));
  expect(await screen.findByText(/试卷篮已变更/)).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: '按最新试卷篮重新生成' }));
  await screen.findByRole('heading', { name: '方案 3' });
  expect(submitted.at(-1)).toEqual([]);
});

const previewPlan = {
  id: 'original',
  title: 'Preview draft',
  questions: [],
  actualMarks: 1,
  printedMarks: 1,
  actualQuestions: 0,
  targetMarks: 1,
  exactTarget: true,
  downloadUrl: '/download',
};

async function generatePreviewPlan() {
  render(<ComposerView onOpen={vi.fn()} />);
  const generate = screen.getByRole<HTMLButtonElement>('button', { name: '生成选题方案' });
  await waitFor(() => expect(generate.disabled).toBe(false));
  fireEvent.click(generate);
  await screen.findByRole('heading', { name: previewPlan.title });
  return generate;
}

test('preview drains the latest header once after a busy action fails, without a retry loop', async () => {
  let fail!: (e: Error) => void;
  let attempts = 0;
  const patches: string[] = [];
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url === '/api/compositions') {
      if (attempts++ === 0) return previewPlan;
      return new Promise((_, reject) => {
        fail = reject;
      });
    }
    if (url.endsWith('/render-preview'))
      return { totalPages: 1, pages: [{ page: 1, url: '/one.png' }] };
    if (options?.method === 'PATCH') {
      patches.push(JSON.parse(options.body as string).title);
      throw Error('save failed');
    }
    return {};
  });
  const generate = await generatePreviewPlan();
  fireEvent.click(screen.getByRole('button', { name: '真实打印预览' }));
  await screen.findByRole('img', { name: /学生试卷真实打印预览/ });
  vi.useFakeTimers();
  try {
    fireEvent.click(generate);
    const input = screen.getByLabelText('试卷标题');
    fireEvent.change(input, { target: { value: 'First' } });
    fireEvent.change(input, { target: { value: 'Final' } });
    await act(() => vi.advanceTimersByTimeAsync(500));
    expect(patches).toEqual([]);
    await act(async () => fail(Error('generate failed')));
    await act(() => vi.advanceTimersByTimeAsync(320));
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(patches).toEqual(['Final']);
    expect(screen.getByText('save failed')).toBeTruthy();
  } finally {
    vi.useRealTimers();
  }
});

test('subtitle counts Unicode characters after trimming and sends all 100 to the server', async () => {
  vi.mocked(request).mockImplementation(async (url) =>
    url === '/api/compositions' ? previewPlan : {},
  );
  const generate = await generatePreviewPlan();
  const input = screen.getByLabelText<HTMLInputElement>('副标题 / 班级');
  const boundary = '𠮷'.repeat(100);
  fireEvent.change(input, { target: { value: '\t' + boundary + 'X' } });
  expect(input.value).toBe(boundary);
  fireEvent.change(input, { target: { value: ' ' + boundary + ' ' } });
  fireEvent.click(generate);
  const posts = vi.mocked(request).mock.calls.filter(([url]) => url === '/api/compositions');
  expect(JSON.parse(posts.at(-1)![1]!.body as string).layout.subtitle).toBe(boundary);
  await waitFor(() => expect(generate.disabled).toBe(false));
});

test('out-of-range minutes stay editable and block submission and export until corrected', async () => {
  vi.mocked(request).mockImplementation(async (url) =>
    url === '/api/compositions' ? previewPlan : {},
  );
  const generate = await generatePreviewPlan();
  const input = screen.getByRole<HTMLInputElement>('spinbutton', { name: '整卷计时（分钟）' });
  for (const value of ['0', '481', '1.5']) {
    fireEvent.change(input, { target: { value } });
    expect(input.value).toBe(value);
    expect(input.getAttribute('aria-invalid')).toBe('true');
    expect(generate.disabled).toBe(true);
    expect(screen.getByRole<HTMLButtonElement>('button', { name: '导出文件' }).disabled).toBe(true);
  }
  fireEvent.change(input, { target: { value: '48' } });
  expect(generate.disabled).toBe(false);
  fireEvent.click(generate);
  const posts = vi.mocked(request).mock.calls.filter(([url]) => url === '/api/compositions');
  expect(JSON.parse(posts.at(-1)![1]!.body as string).layout.minutes).toBe(48);
  await screen.findByRole('heading', { name: previewPlan.title });
});

test.each([
  ['学科', '9708'],
  ['卷别', 'paper2'],
  ['组卷方式', 'paper'],
])('switching %s clears a previous generation failure', async (label, value) => {
  vi.mocked(request).mockImplementation(async (url) => {
    if (url === '/api/compositions') throw Error('旧条件错误');
    return {};
  });
  render(<ComposerView onOpen={vi.fn()} />);
  const generate = screen.getByRole<HTMLButtonElement>('button', { name: '生成选题方案' });
  await waitFor(() => expect(generate.disabled).toBe(false));
  fireEvent.click(generate);
  await screen.findByText('旧条件错误');
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
  expect(screen.queryByText('旧条件错误')).toBeNull();
});

test('canonical header saves once even with BOM, zero-width characters, and surrounding whitespace', async () => {
  const title = '\uFEFFClass A';
  const subtitle = '\uFEFFClass\u200B A\u200D';
  const patches: unknown[] = [];
  vi.mocked(request).mockImplementation(async (url, options) => {
    if (url === '/api/compositions') return previewPlan;
    if (url.endsWith('/render-preview'))
      return { totalPages: 1, pages: [{ page: 1, url: '/one.png' }] };
    if (options?.method === 'PATCH') {
      patches.push(JSON.parse(options.body as string));
      // The Rust response trims Unicode White_Space, preserving the format characters.
      return {
        ...previewPlan,
        id: 'revision-' + patches.length,
        title,
        layout: { style: 'exam', subtitle, cover: true, minutes: null },
      };
    }
    return {};
  });
  await generatePreviewPlan();
  fireEvent.click(screen.getByRole('button', { name: '真实打印预览' }));
  await screen.findByRole('img', { name: /学生试卷真实打印预览/ });
  vi.useFakeTimers();
  try {
    fireEvent.change(screen.getByLabelText('试卷标题'), { target: { value: '  ' + title + ' ' } });
    fireEvent.change(screen.getByLabelText('副标题 / 班级'), {
      target: { value: '\u3000' + subtitle + '\u00A0' },
    });
    await act(() => vi.advanceTimersByTimeAsync(320));
    expect(screen.getByRole('heading', { name: 'Class A' }).textContent).toBe(title);
    await act(() => vi.advanceTimersByTimeAsync(1000));
    expect(patches).toEqual([
      { action: 'layout', title, layout: { style: 'exam', subtitle, cover: true, minutes: null } },
    ]);
  } finally {
    vi.useRealTimers();
  }
});

test.each(['insertText', 'insertFromPaste'])(
  'minutes badInput on %s blocks generation and exports even when the exposed value stays empty',
  async (inputType) => {
    vi.mocked(request).mockImplementation(async (url) =>
      url === '/api/compositions' ? previewPlan : {},
    );
    const generate = await generatePreviewPlan();
    const input = screen.getByRole<HTMLInputElement>('spinbutton', { name: '整卷计时（分钟）' });
    const exportBtn = screen.getByRole<HTMLButtonElement>('button', { name: '导出文件' });
    const folder = screen.getByRole<HTMLButtonElement>('button', { name: '导出并打开文件夹' });

    // jsdom does not emulate the browser retaining a malformed number-editing buffer.
    let badInput = true;
    const nativeValidity = input.validity;
    Object.defineProperty(input, 'validity', {
      get: () => ({ badInput, valid: !badInput && nativeValidity.valid }),
    });
    fireEvent.input(input, { inputType, data: '-' });
    expect(input.value).toBe('');
    expect(input.getAttribute('aria-invalid')).toBe('true');
    expect(generate.disabled).toBe(true);
    expect(folder.disabled).toBe(true);
    expect(exportBtn.disabled).toBe(true);
    fireEvent.submit(generate.closest('form')!);
    fireEvent.click(exportBtn);
    expect(
      vi.mocked(request).mock.calls.filter(([url]) => url === '/api/compositions'),
    ).toHaveLength(1);
    expect(vi.mocked(request).mock.calls.some(([url]) => url.endsWith('/export'))).toBe(false);

    badInput = false;
    fireEvent.input(input, { target: { value: '0048' } });
    expect(input.value).toBe('0048');
    expect(generate.disabled).toBe(false);
    fireEvent.click(generate);
    expect(
      JSON.parse(vi.mocked(request).mock.calls.at(-1)![1]!.body as string).layout.minutes,
    ).toBe(48);
    await waitFor(() => expect(generate.disabled).toBe(false));
    fireEvent.input(input, { target: { value: '' }, inputType: 'deleteContentBackward' });
    expect(input.getAttribute('aria-invalid')).toBe('false');
    expect(folder.disabled).toBe(false);
    fireEvent.click(generate);
    expect(
      JSON.parse(vi.mocked(request).mock.calls.at(-1)![1]!.body as string).layout.minutes,
    ).toBeNull();
    await waitFor(() => expect(generate.disabled).toBe(false));
  },
);

test.each(['generate', 'generate error', 'layout PATCH', 'folder export'])(
  'changing the Coverage seed discards a late %s completion without unlocking a newer request',
  async (operation) => {
    let finishOld!: (value: unknown) => void;
    let failOld!: (error: Error) => void;
    const old = new Promise((resolve, reject) => {
      finishOld = resolve;
      failOld = reject;
    });
    let finishNew!: (value: unknown) => void;
    const newer = new Promise((resolve) => {
      finishNew = resolve;
    });
    const newPlan = { ...previewPlan, id: 'new-plan', title: '新考纲方案' };
    vi.mocked(request).mockImplementation(async (url, options) => {
      if (url === '/api/compositions') {
        const { syllabusTagIds } = JSON.parse(options!.body as string);
        if (syllabusTagIds.includes('new-topic')) return newer;
        if (operation.startsWith('generate')) return old;
        return previewPlan;
      }
      if (url === '/api/compositions/original' || url.endsWith('/export')) return old;
      return {};
    });
    const onOpen = vi.fn();
    const seed = {
      subject: '9702',
      paper: 'paper1',
      from: '2020',
      to: '2025',
      tagIds: ['old-topic'],
    };
    const { rerender } = render(<ComposerView onOpen={onOpen} seed={seed} />);
    const generate = screen.getByRole<HTMLButtonElement>('button', { name: '生成选题方案' });
    await waitFor(() => expect(generate.disabled).toBe(false));
    fireEvent.click(generate);
    if (!operation.startsWith('generate')) {
      await screen.findByRole('heading', { name: previewPlan.title });
      if (operation === 'layout PATCH') {
        fireEvent.change(screen.getByLabelText('副标题 / 班级'), { target: { value: '旧布局' } });
        fireEvent.click(screen.getByRole('button', { name: '真实打印预览' }));
      } else {
        fireEvent.click(screen.getByRole('button', { name: '导出并打开文件夹' }));
      }
      await waitFor(() =>
        expect(
          vi
            .mocked(request)
            .mock.calls.some(([url, options]) =>
              operation === 'layout PATCH' ? options?.method === 'PATCH' : url.endsWith('/export'),
            ),
        ).toBe(true),
      );
    }

    // Same subject and paper: the new topic seed alone must invalidate mutations.
    rerender(<ComposerView onOpen={onOpen} seed={{ ...seed, tagIds: ['new-topic'] }} />);
    expect(screen.queryByRole('heading', { name: previewPlan.title })).toBeNull();
    expect(generate.disabled).toBe(false);
    fireEvent.click(generate);
    await act(async () => {
      if (operation === 'generate error') failOld(Error('旧方案错误'));
      else if (operation === 'folder export') finishOld({ id: 'old-export', path: '/old-export' });
      else finishOld(previewPlan);
    });
    expect(screen.queryByRole('heading', { name: previewPlan.title })).toBeNull();
    expect(screen.queryByText('旧方案错误')).toBeNull();
    expect(generate.matches(':disabled')).toBe(true);
    expect(vi.mocked(request).mock.calls.some(([url]) => url.endsWith('/open-folder'))).toBe(false);
    await act(async () => finishNew(newPlan));
    expect(screen.getByRole('heading', { name: newPlan.title })).toBeTruthy();
    expect(screen.queryByText('/old-export')).toBeNull();
    expect(generate.disabled).toBe(false);
  },
);

test.each(['打开方案', '打印预览', '复制并编辑'])('opens saved history via %s', async (action) => {
  const plan = {
    id: 'old',
    title: '期末试卷',
    subject: '9708',
    paperType: 'paper2essay',
    mode: 'paper',
    layout: { style: 'wide', minutes: 24, subtitle: '二班', cover: false },
    targetMarks: 20,
    actualMarks: 20,
    printedMarks: 20,
    exactTarget: true,
    actualQuestions: 0,
    questions: [],
    downloadUrl: '/old',
  };
  vi.mocked(request).mockImplementation(async (url, opts) => {
    if (url === '/api/compositions') return { compositions: [{ id: plan.id, title: plan.title }] };
    if (url.endsWith('/render-preview'))
      return { document: 'student', totalPages: 1, pages: [{ page: 1, url: '/old/page1' }] };
    if (url === '/api/compositions/old')
      return opts?.method === 'PATCH'
        ? {
            ...plan,
            id: 'copy',
            title: JSON.parse(opts.body as string).title,
            downloadUrl: '/copy',
          }
        : plan;
    return {};
  });
  render(<ComposerView onOpen={vi.fn()} />);
  fireEvent.click(screen.getByText('历史组卷记录'));
  fireEvent.click(await screen.findByRole('button', { name: action }));
  await screen.findByRole('heading', {
    name: action === '复制并编辑' ? '期末试卷（副本）' : '期末试卷',
  });
  expect(screen.getByLabelText<HTMLSelectElement>('学科').value).toBe('9708');
  expect(screen.getByLabelText<HTMLInputElement>('整卷计时（分钟）').value).toBe('24');
  if (action === '打印预览')
    expect((await screen.findByRole('img')).getAttribute('src')).toBe('/old/page1');
  expect(vi.mocked(request).mock.calls.filter(([, opts]) => opts?.method === 'PATCH')).toHaveLength(
    action === '复制并编辑' ? 1 : 0,
  );
});

test('selects each PDF and ZIP export format and downloads with matching extension', async () => {
  const downloads: { href: string; download: string }[] = [];
  const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    downloads.push({ href: this.getAttribute('href') || '', download: this.download });
  });
  try {
    vi.mocked(request).mockImplementation(async (url, opts) => {
      if (url === '/api/compositions') return previewPlan;
      if (url === '/api/compositions/original/export') {
        const format = JSON.parse(opts!.body as string).format;
        return {
          id: `exp-${format}`,
          url: `/api/exports/exp-${format}`,
          path: `/exports/exp-${format}.${format === 'zip' ? 'zip' : 'pdf'}`,
          format,
        };
      }
      return {};
    });
    await generatePreviewPlan();
    const select = screen.getByRole<HTMLSelectElement>('combobox', { name: '导出格式' });
    const exportBtn = screen.getByRole<HTMLButtonElement>('button', { name: '导出文件' });
    for (const [format, ext] of [
      ['student_pdf', '.pdf'],
      ['mark_scheme_pdf', '.pdf'],
      ['combined_pdf', '.pdf'],
      ['zip', '.zip'],
    ] as const) {
      fireEvent.change(select, { target: { value: format } });
      fireEvent.click(exportBtn);
      await waitFor(() =>
        expect(downloads.some((item) => item.href === `/api/exports/exp-${format}`)).toBe(true),
      );
      expect(downloads.at(-1)?.download.endsWith(ext)).toBe(true);
    }
    const exportCalls = vi
      .mocked(request)
      .mock.calls.filter(([url]) => url === '/api/compositions/original/export')
      .map(([, opts]) => JSON.parse(opts!.body as string).format);
    expect(exportCalls).toEqual(['student_pdf', 'mark_scheme_pdf', 'combined_pdf', 'zip']);
  } finally {
    clickSpy.mockRestore();
  }
});

test('loads an initialComposition handed off from the Question Bank basket', async () => {
  vi.mocked(request).mockResolvedValue({});
  const handedOff = {
    id: 'basket-comp-1',
    title: '力学自选卷',
    subject: '9702',
    paperType: 'paper2',
    mode: 'assignment',
    layout: { style: 'exam' as const, subtitle: '', cover: true, minutes: null },
    actualQuestions: 2,
    actualMarks: 12,
    printedMarks: 12,
    targetMarks: 12,
    exactTarget: true,
    downloadUrl: '/api/compositions/basket-comp-1/download',
    questions: [
      { id: 'q2', paperId: '9702_s24_22', questionRef: '2', marks: 7, members: 1 },
      { id: 'q1', paperId: '9702_s24_22', questionRef: '1', marks: 5, members: 1 },
    ],
  };
  render(<ComposerView onOpen={vi.fn()} initialComposition={handedOff} />);
  expect(await screen.findByRole('heading', { name: '力学自选卷' })).toBeTruthy();
  const buttons = screen.getAllByRole('button', { name: /^打开组卷题目 / });
  expect(buttons.map((b) => b.getAttribute('aria-label'))).toEqual([
    '打开组卷题目 9702_s24_22 2',
    '打开组卷题目 9702_s24_22 1',
  ]);
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '导出文件' }).disabled).toBe(false);
});
