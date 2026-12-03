import { useEffect, useState } from 'react';
import { refreshPacks } from './subjectPacks';

export function useLibrarySync() {
  const [revision, reload] = useState(0);
  useEffect(() => {
    void refreshPacks().catch(() => {});
  }, [revision]);
  return () => reload((value) => value + 1);
}
