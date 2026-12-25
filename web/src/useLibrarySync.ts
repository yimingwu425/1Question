import { useCallback, useEffect, useState } from 'react';
import { formatError, request, type LibrarySummary } from './api';
import { refreshPacks } from './subjectPacks';

export function useLibrarySync() {
  const [revision, setRevision] = useState(0);
  const [libraryCount, setLibraryCount] = useState<number | null>(null);
  const [syncError, setSyncError] = useState('');
  const [retrying, setRetrying] = useState(false);

  useEffect(() => {
    let active = true;
    if (revision > 0) setRetrying(true);
    refreshPacks()
      .then(() => {
        if (active) setSyncError('');
      })
      .catch((err) => {
        if (active) setSyncError(formatError(err, '无法读取学科目录'));
      })
      .finally(() => {
        if (active) setRetrying(false);
      });
    void request<LibrarySummary>('/api/library-summary')
      .then((summary) => {
        if (active && typeof summary?.total_questions === 'number') {
          setLibraryCount(summary.total_questions);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [revision]);

  const markNonEmpty = useCallback((added = 1) => {
    setLibraryCount((current) => Math.max(1, (current ?? 0) + Math.max(1, added)));
  }, []);

  const reload = useCallback((added?: number) => {
    if (typeof added === 'number' && added > 0) {
      setLibraryCount((current) => Math.max(1, (current ?? 0) + added));
    }
    setRevision((value) => value + 1);
  }, []);

  const dismissError = useCallback(() => {
    setSyncError('');
  }, []);

  return { libraryCount, reload, markNonEmpty, syncError, retrying, dismissError };
}
