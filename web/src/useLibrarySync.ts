import { useCallback, useEffect, useState } from 'react';
import { request, type LibrarySummary } from './api';
import { refreshPacks } from './subjectPacks';

export function useLibrarySync() {
  const [revision, setRevision] = useState(0);
  const [libraryCount, setLibraryCount] = useState<number | null>(null);

  useEffect(() => {
    let active = true;
    void refreshPacks().catch(() => {});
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

  const reload = useCallback(() => {
    setRevision((value) => value + 1);
  }, []);

  return { libraryCount, reload };
}
