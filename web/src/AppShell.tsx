import { useEffect, useState } from 'react';
import { BarChart3, BookOpen, FileText, Package } from 'lucide-react';
import { formatError, request } from './api';
import type { PreviewRole, Question } from './api';
import { BankView } from './BankView';
import { CoverageView } from './CoverageView';
import { ErrorBoundary } from './ErrorBoundary';
import { ComposerView } from './LibraryTools';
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

type ShellError = {
  id: string;
  message: string;
};

export function App() {
  const [page, setPage] = useState(pageFromHash);
  const [visitedCompose, setVisitedCompose] = useState(page === 'compose');
  const [shellError, setShellError] = useState<ShellError | null>(null);
  const [composeSeed, setComposeSeed] = useState<ComposerSeed>();
  const [openRole, setOpenRole] = useState<PreviewRole>('qp');
  const [basketWrites, setBasketWrites] = useState({ pending: 0, revision: 0 });
  const w = useWorkspace();
  const { reload: reloadPacks, syncError, retrying: syncRetrying, dismissError } = useLibrarySync();
  useEffect(() => {
    const update = () => {
      const next = pageFromHash();
      setPage(next);
      setShellError(null);
      if (next === 'compose') setVisitedCompose(true);
    };
    window.addEventListener('hashchange', update);
    return () => window.removeEventListener('hashchange', update);
  }, []);
  async function open(id: string) {
    setShellError(null);
    try {
      setOpenRole('qp');
      w.setQuestion(await request<Question>('/api/questions/' + encodeURIComponent(id)));
    } catch (e) {
      setShellError({ id, message: formatError(e, '无法打开该题目') });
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
          <div className="shell-banner warning inline-alert" role="status" aria-live="polite">
            <span>学科目录同步失败，当前使用内置目录：{syncError}</span>
            <div className="inline-alert-actions">
              <button
                type="button"
                className="secondary"
                disabled={syncRetrying}
                onClick={reloadPacks}
              >
                {syncRetrying ? '正在重试…' : '重试同步'}
              </button>
              <button type="button" className="text-button" onClick={dismissError}>
                忽略
              </button>
            </div>
          </div>
        )}
        {shellError && (
          <div className="shell-alert warning inline-alert" role="alert">
            <span>{shellError.message}</span>
            <div className="inline-alert-actions">
              <button type="button" className="secondary" onClick={() => void open(shellError.id)}>
                重试打开
              </button>
              <button type="button" className="text-button" onClick={() => setShellError(null)}>
                关闭
              </button>
            </div>
          </div>
        )}
        {page === 'coverage' && (
          <ErrorBoundary resetKey={page} title="考纲与分布视图暂时无法显示">
            <CoverageView
              onFind={w.findPoint}
              onCompose={(seed) => {
                setComposeSeed(seed);
                location.hash = '/compose';
              }}
            />
          </ErrorBoundary>
        )}
        {page === 'bank' && (
          <ErrorBoundary resetKey={page} title="题库挑题视图暂时无法显示">
            <BankView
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
            />
          </ErrorBoundary>
        )}
        {visitedCompose && (
          <div hidden={page !== 'compose'}>
            <ErrorBoundary resetKey={page} title="智能组卷视图暂时无法显示">
              <ComposerView
                onOpen={(id) => void open(id)}
                seed={composeSeed}
                visible={page === 'compose'}
                basketPending={basketWrites.pending > 0}
                basketRevision={basketWrites.revision}
              />
            </ErrorBoundary>
          </div>
        )}
        {page === 'packs' && (
          <ErrorBoundary resetKey={page} title="数据包管理视图暂时无法显示">
            <PacksView onChange={reloadPacks} />
          </ErrorBoundary>
        )}
      </main>
      {w.question && (
        <ErrorBoundary
          resetKey={`${w.question.id}:${openRole}`}
          title="题目预览窗口暂时无法显示"
          description="打开该题预览时发生异常。你可以重试打开，或关闭窗口继续浏览其他题目。"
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
