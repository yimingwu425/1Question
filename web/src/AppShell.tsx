import { useEffect, useState } from 'react';
import { BarChart3, BookOpen, FileText, Package } from 'lucide-react';
import { request } from './api';
import type { PreviewRole, Question } from './api';
import { BankView } from './BankView';
import { CoverageView } from './CoverageView';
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
  const [composeSeed, setComposeSeed] = useState<ComposerSeed>();
  const [openComposition, setOpenComposition] = useState<Composition>();
  const [openRole, setOpenRole] = useState<PreviewRole>('qp');
  const [basketWrites, setBasketWrites] = useState({ pending: 0, revision: 0 });
  const w = useWorkspace();
  const reloadPacks = useLibrarySync();
  useEffect(() => {
    const update = () => {
      const next = pageFromHash();
      setPage(next);
      if (next === 'compose') setVisitedCompose(true);
    };
    window.addEventListener('hashchange', update);
    return () => window.removeEventListener('hashchange', update);
  }, []);
  async function open(id: string) {
    setError('');
    try {
      setOpenRole('qp');
      w.setQuestion(await request<Question>('/api/questions/' + encodeURIComponent(id)));
    } catch (e) {
      setError((e as Error).message);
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
        {error && <p role="alert">{error}</p>}
        {page === 'coverage' && (
          <CoverageView
            onFind={w.findPoint}
            onCompose={(seed) => {
              setOpenComposition(undefined);
              setComposeSeed(seed);
              location.hash = '/compose';
            }}
          />
        )}
        {page === 'bank' && (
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
            onOpenComposition={(composition) => {
              setOpenComposition(composition);
              setVisitedCompose(true);
              location.hash = '/compose';
            }}
          />
        )}
        {visitedCompose && (
          <div hidden={page !== 'compose'}>
            <ComposerView
              onOpen={(id) => void open(id)}
              seed={composeSeed}
              initialComposition={openComposition}
              visible={page === 'compose'}
              basketPending={basketWrites.pending > 0}
              basketRevision={basketWrites.revision}
            />
          </div>
        )}
        {page === 'packs' && <PacksView onChange={reloadPacks} />}
      </main>
      {w.question && (
        <QuestionDialog
          key={w.question.id + openRole}
          initialRole={openRole}
          question={w.question}
          close={() => w.setQuestion(null)}
        />
      )}
    </>
  );
}
