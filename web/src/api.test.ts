import { describe, it, expect, vi, afterEach } from 'vitest';
import {
  ApiRequestError,
  exportActionLabel,
  exportFilename,
  formatError,
  request,
  subjectLabel,
  questionSummary,
  Question,
} from './api';

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('truthful learning states', () => {
  it('renders syllabus subject', () => {
    expect(subjectLabel('9708')).toBe('经济');
    expect(subjectLabel('9702')).toBe('物理');
  });
});
it('never presents page 14 question 30 as the text of question 31 or 32', () => {
  const page = '14 © UCLES 2023 9702/12/O/N/23 30 A fine mist of oil droplets is sprayed into air.';
  for (const ref of ['31', '32']) {
    const q: Question = {
      id: ref,
      subject: '9702',
      question_no: ref,
      status: 'legacy_unreviewed',
      text_scope: 'whole_page_includes_adjacent_content',
      text: page,
      qp_pages: [14],
    };
    const summary = questionSummary(q);
    expect(summary).toContain('原卷第 14 页');
    expect(summary).toContain(`第 ${ref} 题`);
    expect(summary).not.toContain('oil droplets');
    expect(summary).not.toContain('UCLES');
  }
});

it('parses structured ApiRequestError fields and maps export format labels', async () => {
  vi.stubGlobal(
    'fetch',
    vi.fn(
      async () =>
        new Response(
          JSON.stringify({
            error: 'PDF 引擎超时',
            code: 'PDF_ENGINE_TIMEOUT',
            retryable: true,
            hint: '请稍后重试',
            request_id: 'a1b2c3d4',
          }),
          { status: 408 },
        ),
    ),
  );
  let caught: unknown;
  try {
    await request('/api/files/1/pages/1');
  } catch (e) {
    caught = e;
  }
  expect(caught).toBeInstanceOf(ApiRequestError);
  const apiErr = caught as ApiRequestError;
  expect(apiErr.code).toBe('PDF_ENGINE_TIMEOUT');
  expect(apiErr.retryable).toBe(true);
  expect(apiErr.requestId).toBe('a1b2c3d4');
  expect(formatError(apiErr)).toBe('PDF 引擎超时（请稍后重试）');

  expect(exportFilename('zip')).toBe('1Question-paper.zip');
  expect(exportFilename('combined_pdf')).toBe('1Question-combined.pdf');
  expect(exportActionLabel('zip')).toBe('导出试卷、评分卷和考纲报告');
  expect(exportActionLabel('student_pdf')).toBe('导出学生试卷 PDF');
});
