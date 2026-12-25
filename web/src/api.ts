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
export async function request<T>(path: string, options: RequestInit = {}): Promise<T> {
  const r = await fetch(path, {
    ...options,
    headers: {
      ...(options.body instanceof FormData ? {} : { 'Content-Type': 'application/json' }),
      ...options.headers,
    },
  });
  if (!r.ok) {
    let s = await r.text();
    try {
      const detail = JSON.parse(s);
      if (typeof detail.error === 'string') s = detail.error;
    } catch {}
    throw new Error(s.slice(0, 300) || `请求失败 (${r.status})`);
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
