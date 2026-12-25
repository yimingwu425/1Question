import { useEffect, useState } from 'react';
import { BarChart3, BookOpen, FileText, Package } from 'lucide-react';
import { formatError, request } from './api';
import type { PreviewRole, Question } from './api';
import { BankView } from './BankView';
import { CoverageView } from './CoverageView';
import { ErrorBoundary } from './ErrorBoundary';
import { ComposerView, type Composition } from './LibraryTools';
import type { ComposerSeed } from './ComposerSyllabus';
import { PacksView } from './PacksView';
import { QuestionDialog } from './QuestionDialog';
import { ThemeToggle } from './ThemeControl';
import { useLibrarySync } from './useLibrarySync';
import { pageFromHash, useWorkspace } from './useWorkspace';

const nav = [
  ['coverage', BarChart3, '考纲与分布'],
  ['bank', BookOpen, '题库挑题'],
  ['compose', FileText, '智能组卷'],
  ['packs', Package, '数据包管理'],
] as const;

export function App() {
  const [page, setPage] = useState(pageFromHash);
  const [visitedCompose, setVisitedCompose] = useState(page === 'compose');
  const [error, setError] = useState('');
  const [failedOpenId, setFailedOpenId] = useState('');
  const [composeSeed, setComposeSeed] = useState<ComposerSeed>();
  const [openComposition, setOpenComposition] = useState<Composition>();
  const [openRole, setOpenRole] = useState<PreviewRole>('qp');
  const [basketWrites, setBasketWrites] = useState({ pending: 0, revision: 0 });
  const w = useWorkspace();
  const {
    libraryCount,
    reload: reloadPacks,
    syncError,
    retrying: syncRetrying,
    dismissError: dismissSyncError,
  } = useLibrarySync();
  useEffect(() => {
    const update = () => {
      const next = pageFromHash();
      setPage(next);
      setError('');
      setFailedOpenId('');
      if (next === 'compose') setVisitedCompose(true);
    };
    window.addEventListener('hashchange', update);
    return () => window.removeEventListener('hashchange', update);
  }, []);
  async function open(id: string) {
    setError('');
    setFailedOpenId('');
    try {
      setOpenRole('qp');
      w.setQuestion(await request<Question>('/api/questions/' + encodeURIComponent(id)));
    } catch (e) {
      setFailedOpenId(id);
      setError(formatError(e, '题目加载失败'));
    }
  }
  return (
    <>
      <a
        className="pd-skip-link"
        href="#pd-main"
        onClick={(event) => {
          event.preventDefault();
          document.getElementById('pd-main')?.focus();
        }}
      >
        跳到主要内容
      </a>
      <aside className="rail">
        <div className="brand">
          <img src="/icons/v2/app-icon.png" width="36" height="36" alt="" className="brand-icon" />
          <div className="brand-name">1Question</div>
        </div>
        <nav aria-label="主导航">
          {nav.map(([id, Icon, label]) => (
            <button
              key={id}
              className={id === page ? 'selected' : ''}
              aria-current={id === page ? 'page' : undefined}
              onClick={() => {
                location.hash = '/' + id;
              }}
            >
              <Icon size={18} /> <span>{label}</span>
            </button>
          ))}
        </nav>
        <div className="rail-footer">
          <ThemeToggle storageKey="1question.theme" />
        </div>
      </aside>
      <main id="pd-main" tabIndex={-1} className="main">
        {syncError && (
          <div className="inline-alert sync-banner" role="status">
            <span>学科目录同步失败：{syncError}</span>
            <div className="inline-alert-actions">
              <button
                type="button"
                className="secondary"
                disabled={syncRetrying}
                onClick={() => reloadPacks()}
              >
                {syncRetrying ? '正在同步…' : '重试同步'}
              </button>
              <button type="button" className="text-button" onClick={dismissSyncError}>
                忽略
              </button>
            </div>
          </div>
        )}
        {error && (
          <div className="error inline-alert" role="alert">
            <span>{error}</span>
            <div className="inline-alert-actions">
              {failedOpenId && (
                <button type="button" className="secondary" onClick={() => void open(failedOpenId)}>
                  重试
                </button>
              )}
              <button
                type="button"
                className="text-button"
                onClick={() => {
                  setError('');
                  setFailedOpenId('');
                }}
              >
                关闭
              </button>
            </div>
          </div>
        )}
        {page === 'coverage' && (
          <ErrorBoundary resetKey={page} title="考纲与分布视图暂时无法显示">
            <CoverageView
              libraryCount={libraryCount}
              onFind={w.findPoint}
              onCompose={(seed) => {
                setOpenComposition(undefined);
                setComposeSeed(seed);
                setVisitedCompose(true);
                setPage('compose');
                location.hash = '/compose';
              }}
            />
          </ErrorBoundary>
        )}
        {page === 'bank' && (
          <ErrorBoundary resetKey={page} title="题库挑题视图暂时无法显示">
            <BankView
              libraryCount={libraryCount}
              initialState={w.bankState}
              onState={w.setBankState}
              initialTag={w.pointFilter}
              subject={w.subject}
              query={w.query}
              onSubject={w.setSubject}
              onQuery={w.setQuery}
              onBasketWrite={(pending) =>
                setBasketWrites((current) => ({
                  pending: current.pending + (pending ? 1 : -1),
                  revision: current.revision + (pending ? 0 : 1),
                }))
              }
              onOpen={(question, role = 'qp') => {
                setOpenRole(role);
                w.setQuestion(question);
              }}
              onOpenComposition={(composition) => {
                setOpenComposition(composition);
                setVisitedCompose(true);
                setPage('compose');
                location.hash = '/compose';
              }}
            />
          </ErrorBoundary>
        )}
        {visitedCompose && (
          <div hidden={page !== 'compose'}>
            <ErrorBoundary resetKey={page} title="智能组卷视图暂时无法显示">
              <ComposerView
                libraryCount={libraryCount}
                onOpen={(id) => void open(id)}
                seed={composeSeed}
                initialComposition={openComposition}
                onConsumeInitialComposition={() => setOpenComposition(undefined)}
                visible={page === 'compose'}
                basketPending={basketWrites.pending > 0}
                basketRevision={basketWrites.revision}
              />
            </ErrorBoundary>
          </div>
        )}
        {page === 'packs' && (
          <ErrorBoundary resetKey={page} title="数据包管理视图暂时无法显示">
            <PacksView onChange={(added) => reloadPacks(added)} />
          </ErrorBoundary>
        )}
      </main>
      {w.question && (
        <ErrorBoundary
          resetKey={`${w.question.id}:${openRole}`}
          title="题目预览窗口暂时无法显示"
          onDismiss={() => w.setQuestion(null)}
          dismissLabel="关闭窗口"
        >
          <QuestionDialog
            key={w.question.id + openRole}
            initialRole={openRole}
            question={w.question}
            close={() => w.setQuestion(null)}
          />
        </ErrorBoundary>
      )}
    </>
  );
}
