import { subjectName } from './subjectPacks';
export type PreviewRole = 'qp' | 'ms';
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
export class ApiRequestError extends Error {
  status: number;
  code?: string;
  retryable: boolean;
  hint?: string;
  requestId?: string;
  constructor(
    message: string,
    options: {
      status: number;
      code?: string;
      retryable?: boolean;
      hint?: string;
      requestId?: string;
    },
  ) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = options.status;
    this.code = options.code;
    this.retryable = options.retryable ?? options.status >= 500;
    this.hint = options.hint;
    this.requestId = options.requestId;
  }
}
const defaultHints: Record<string, string> = {
  PDF_ENGINE_TIMEOUT: 'PDF 渲染超时，请点击重试或直接打开完整原卷。',
  PDF_ENGINE_UNAVAILABLE: '本地 PDF 引擎未就绪，请检查 PdfCraft 安装或使用完整原卷预览。',
  PDF_PAGE_UNPROCESSABLE: '该 PDF 页面可能存在格式异常，请打开完整原卷核对。',
  PDF_TEXT_LAYER_UNREADABLE: '该 PDF 页面文字层不完整或为扫描件，请直接查看原卷。',
  INTERNAL_ERROR: '服务暂时遇到异常，请稍后重试。',
};
export function formatError(error: unknown, fallback = '请求失败，请稍后重试'): string {
  if (error instanceof ApiRequestError) {
    const hint = error.hint || (error.code ? defaultHints[error.code] : undefined);
    if (hint && !error.message.includes(hint)) return `${error.message}（${hint}）`;
    return error.message || fallback;
  }
  if (error instanceof Error && error.message) return error.message;
  return fallback;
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
    let message = await r.text();
    let code: string | undefined;
    let retryable: boolean | undefined;
    let hint: string | undefined;
    let requestId: string | undefined;
    try {
      const detail = JSON.parse(message) as Record<string, unknown>;
      if (typeof detail.error === 'string') message = detail.error;
      if (typeof detail.code === 'string') code = detail.code;
      if (typeof detail.retryable === 'boolean') retryable = detail.retryable;
      if (typeof detail.hint === 'string') hint = detail.hint;
      if (typeof detail.request_id === 'string') requestId = detail.request_id;
    } catch {}
    throw new ApiRequestError(message.slice(0, 300) || `请求失败 (${r.status})`, {
      status: r.status,
      code,
      retryable,
      hint,
      requestId,
    });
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
