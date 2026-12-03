import { Question, demo } from './api';

export type Page =
  'home' | 'library' | 'study' | 'notes' | 'imports' | 'analysis' | 'compose' | 'definitions';
export const originalUrl = (q: Question) =>
  q.qp_url || (q.qp_file_id ? '/api/files/' + q.qp_file_id : undefined);
export const normalize = (q: Question): Question => ({
  ...q,
  topic: q.topic || q.topics?.[0],
  is_demo: q.is_demo || q.kind === 'demo' || q.status === 'demo',
});
