import { AnimatePresence, motion, useReducedMotion } from 'framer-motion';
import { X } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { newsTones } from '../data/news';
import type { NewsArticle } from '../data/news';

export function NewsModal({ article, onClose }: { article?: NewsArticle; onClose: () => void }) {
  return createPortal(
    <AnimatePresence mode="wait">
      {article && <ArticleDialog key={article.id} article={article} onClose={onClose} />}
    </AnimatePresence>,
    document.body,
  );
}

function ArticleDialog({ article, onClose }: { article: NewsArticle; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const reduceMotion = useReducedMotion();
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  return (
    <motion.dialog
      ref={dialog}
      aria-labelledby="news-dialog-title"
      onCancel={(event) => { event.preventDefault(); onClose(); }}
      className="bg-glass content-scroll m-auto max-h-[calc(100vh-3rem)] w-[min(92vw,650px)] overflow-y-auto rounded-panel text-primary shadow-overlay backdrop:bg-window/75"
      initial={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: reduceMotion ? 0 : 8 }}
      transition={{ duration: reduceMotion ? 0 : 0.2 }}
    >
      <header className="flex items-start justify-between gap-4 p-6">
        <div>
          <p className="mb-1 text-xs font-semibold uppercase tracking-wide text-accent-emerald">{article.category}</p>
          <h2 id="news-dialog-title" className="text-2xl">{article.title}</h2>
        </div>
        <button autoFocus type="button" aria-label="Close article" onClick={onClose} className="interactive-transition rounded-md border border-ink/10 bg-ink/5 p-2 hover:bg-ink/10">
          <X size={18} aria-hidden="true" />
        </button>
      </header>
      <div aria-hidden="true" className={`h-1 ${newsTones[article.image] ?? 'bg-subtle'}`} />
      <div className="space-y-4 p-6 text-sm leading-relaxed text-secondary">
        {article.body.map((paragraph) => <p key={paragraph}>{paragraph}</p>)}
      </div>
    </motion.dialog>
  );
}
