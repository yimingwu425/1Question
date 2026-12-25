import { describe, it, expect, vi, afterEach } from 'vitest';
import {
  ApiRequestError,
  formatError,
  labelStatus,
  subjectLabel,
  demo,
  questionSummary,
  request,
  Question,
} from './api';
afterEach(() => {
  vi.unstubAllGlobals();
});
describe('truthful learning states', () => {
  it('keeps self assessment states separate', () => {
    expect(labelStatus('hinted')).toBe('提示后会了');
    expect(labelStatus('independent')).toBe('独立做对');
  });
  it('labels demo source unambiguously', () => {
    expect(demo.is_demo).toBe(true);
    expect(demo.source).toContain('非真实试题');
  });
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

describe('structured API errors', () => {
  it('parses code, retryable, hint, and request_id into ApiRequestError', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(
        async () =>
          new Response(
            JSON.stringify({
              error: 'PDF 页面处理超时，请打开原文核对',
              code: 'PDF_ENGINE_TIMEOUT',
              retryable: true,
              hint: 'PDF 渲染超时，请点击重试或直接打开完整原卷。',
              request_id: 'abcd1234',
            }),
            { status: 408 },
          ),
      ),
    );
    await expect(request('/api/questions/1')).rejects.toSatisfy((error: unknown) => {
      expect(error).toBeInstanceOf(ApiRequestError);
      const apiError = error as ApiRequestError;
      expect(apiError.status).toBe(408);
      expect(apiError.code).toBe('PDF_ENGINE_TIMEOUT');
      expect(apiError.retryable).toBe(true);
      expect(apiError.hint).toBe('PDF 渲染超时，请点击重试或直接打开完整原卷。');
      expect(apiError.requestId).toBe('abcd1234');
      expect(formatError(apiError)).toContain('PDF 页面处理超时');
      expect(formatError(apiError)).toContain('请点击重试或直接打开完整原卷');
      return true;
    });
  });

  it('provides plain-language fallback hints for known error codes', () => {
    const error = new ApiRequestError('本地 PDF 引擎尚未就绪', {
      status: 503,
      code: 'PDF_ENGINE_UNAVAILABLE',
      retryable: false,
    });
    expect(formatError(error)).toContain('请检查 PdfCraft 安装');
  });
});
