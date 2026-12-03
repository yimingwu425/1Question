import { useState } from 'react';
import type { BankState } from './BankView';
import { defaultSubject } from './subjectPacks';
import type { Question } from './api';

const pages = ['coverage', 'bank', 'compose', 'packs'] as const;
export type Page = (typeof pages)[number];
export function pageFromHash(): Page {
  return pages.find((page) => location.hash === '#/' + page) ?? 'coverage';
}
export function useWorkspace() {
  const [subject, setSubject] = useState(defaultSubject);
  const [query, setQuery] = useState('');
  const [pointFilter, setPointFilter] = useState('');
  const [bankState, setBankState] = useState<BankState>();
  const [question, setQuestion] = useState<Question | null>(null);

  function findPoint(code: string, keyword: string, tagId?: string) {
    setSubject(code);
    setQuery(tagId ? '' : keyword);
    setPointFilter(tagId || '');
    setBankState(undefined);
    location.hash = '/bank';
  }

  return {
    subject,
    setSubject,
    query,
    setQuery,
    pointFilter,
    bankState,
    setBankState,
    question,
    setQuestion,
    findPoint,
  };
}
