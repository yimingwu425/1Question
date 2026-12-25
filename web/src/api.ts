import { subjectName } from './subjectPacks';
export type PreviewRole = 'qp' | 'ms';
export type ExportFormat = 'zip' | 'student_pdf' | 'mark_scheme_pdf' | 'combined_pdf';
export const EXPORT_FORMATS: {
  value: ExportFormat;
  label: string;
  actionLabel: string;
  filename: string;
}[] = [
  {
    value: 'zip',
    label: '完整 3-PDF 压缩包（ZIP）',
    actionLabel: '导出试卷、评分卷和考纲报告',
    filename: '1Question-paper.zip',
  },
  {
    value: 'student_pdf',
    label: '学生试卷 PDF',
    actionLabel: '导出学生试卷 PDF',
    filename: '1Question-student-paper.pdf',
  },
  {
    value: 'mark_scheme_pdf',
    label: '评分标准 PDF',
    actionLabel: '导出评分标准 PDF',
    filename: '1Question-mark-scheme.pdf',
  },
  {
    value: 'combined_pdf',
    label: '合订版 PDF（试卷 + 评分标准）',
    actionLabel: '导出合订版 PDF',
    filename: '1Question-combined.pdf',
  },
];
export function exportFilename(format: ExportFormat): string {
  return EXPORT_FORMATS.find((item) => item.value === format)?.filename || '1Question-paper.zip';
}
export function exportActionLabel(format: ExportFormat): string {
  return (
    EXPORT_FORMATS.find((item) => item.value === format)?.actionLabel ||
    '导出试卷、评分卷和考纲报告'
  );
}
export interface ScannedPaper {
  subject: string;
  source: string;
  year?: number | null;
  season?: string;
  variant?: string;
  paper_type?: string;
  question_count: number;
}
export interface LibrarySummary {
  total_questions: number;
  scanned_papers: ScannedPaper[];
}
export class ApiRequestError extends Error {
  status: number;
  code?: string;
  retryable?: boolean;
  hint?: string;
  requestId?: string;

  constructor(
    message: string,
    status: number,
    detail?: { code?: string; retryable?: boolean; hint?: string; request_id?: string },
  ) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = status;
    this.code = detail?.code;
    this.retryable = detail?.retryable;
    this.hint = detail?.hint;
    this.requestId = detail?.request_id;
  }
}
export function formatError(err: unknown, fallback = '请求失败，请稍后重试'): string {
  if (err instanceof ApiRequestError) {
    const base = err.message || fallback;
    if (err.hint && !base.includes(err.hint)) return `${base}（${err.hint}）`;
    return base;
  }
  if (err instanceof Error && err.message) return err.message;
  return fallback;
}
export interface PdfRegion {
  page: number;
  bbox: [number, number, number, number];
  page_width: number;
  page_height: number;
  page_rotation?: 0 | 90 | 180 | 270;
}
export interface Question {
  legacy_metadata?: {
    tags?: {
      knowledge_point_cn?: string;
      topic_cn?: string;
      syllabusRef?: string;
      syllabus_ref?: string;
    }[];
  };
  qp_regions?: PdfRegion[];
  ms_regions?: PdfRegion[];
  variant_dedup_key?: string;
  ms_file_id?: string;
  ms_pages?: number[];
  id: string;
  subject: string;
  question_no?: string;
  paper_type?: string;
  qp_pages?: number[];
  qp_file_id?: string;
  text_scope?: string;
  topic?: string;
  title?: string;
  text: string;
  marks?: number;
  year?: number;
  source?: string;
  is_demo?: boolean;
  topics?: string[];
  status?: string;
  kind?: 'real' | 'demo';
  qp_url?: string;
  ms_url?: string;
  answer?: string;
  hints?: string[];
  explanation?: string;
  tags?: string[];
}
export async function request<T>(path: string, options: RequestInit = {}): Promise<T> {
  const r = await fetch(path, {
    ...options,
    headers: {
      ...(options.body instanceof FormData ? {} : { 'Content-Type': 'application/json' }),
      ...options.headers,
    },
  });
  if (!r.ok) {
    const raw = await r.text();
    let msg = raw;
    let meta:
      { code?: string; retryable?: boolean; hint?: string; request_id?: string } | undefined;
    try {
      const detail = JSON.parse(raw) as Record<string, unknown>;
      if (typeof detail.error === 'string') msg = detail.error;
      meta = {
        code: typeof detail.code === 'string' ? detail.code : undefined,
        retryable: typeof detail.retryable === 'boolean' ? detail.retryable : undefined,
        hint: typeof detail.hint === 'string' ? detail.hint : undefined,
        request_id: typeof detail.request_id === 'string' ? detail.request_id : undefined,
      };
    } catch {
      meta = undefined;
    }
    throw new ApiRequestError(msg.slice(0, 300) || `请求失败 (${r.status})`, r.status, meta);
  }
  if (r.status === 204) return undefined as T;
  return r.json();
}
export const subjectLabel = subjectName;

export function questionSummary(q: Question): string {
  if (q.is_demo || q.kind === 'demo' || q.status === 'agent_verified' || q.status === 'reviewed')
    return q.text.slice(0, 150);
  const page = q.qp_pages?.[0] || Number(q.qp_url?.match(/#page=(\d+)/)?.[1] || 0);
  const ref = q.question_no || q.title?.split(' · ').at(-1) || '';
  return page
    ? `原卷第 ${page} 页${ref ? ` · 第 ${ref} 题` : ''}。打开查看完整题干与图表。`
    : '原题页码待核对，请打开原卷按题号定位。';
}
