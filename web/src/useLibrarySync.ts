import { useCallback, useEffect, useState } from 'react';
import { refreshPacks } from './subjectPacks';

export function useLibrarySync() {
  const [revision, setRevision] = useState(0);
  const [syncError, setSyncError] = useState('');
  const [dismissed, setDismissed] = useState(false);
  const [retrying, setRetrying] = useState(false);

  useEffect(() => {
    let active = true;
    setRetrying(true);
    refreshPacks()
      .then(() => {
        if (active) {
          setSyncError('');
          setDismissed(false);
        }
      })
      .catch((error: unknown) => {
        if (active) {
          const message =
            error instanceof Error && error.message ? error.message : '无法连接本地学科目录服务';
          setSyncError(message);
          setDismissed(false);
        }
      })
      .finally(() => {
        if (active) setRetrying(false);
      });
    return () => {
      active = false;
    };
  }, [revision]);

  const reload = useCallback(() => {
    setDismissed(false);
    setRevision((value) => value + 1);
  }, []);

  const dismissError = useCallback(() => {
    setDismissed(true);
  }, []);

  return {
    reload,
    syncError: dismissed ? '' : syncError,
    retrying,
    dismissError,
  };
}
