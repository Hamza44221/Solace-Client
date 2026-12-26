import '@fontsource/bricolage-grotesque/latin-700.css';
import '@fontsource/nunito/latin-700.css';
import { motion, useReducedMotion } from 'framer-motion';
import type { Variants } from 'framer-motion';
import { ArrowRight, LoaderCircle, Play } from 'lucide-react';
import { useState } from 'react';
import { Link } from 'react-router-dom';
import { AccountAvatar } from '../components/AccountAvatar';
import { LaunchConflictModal } from '../components/LaunchConflictModal';
import { NewsModal } from '../components/NewsModal';
import type { AccountProfile } from '../data/account';
import { formatPlaytime } from '../data/instances';
import { navPath } from '../data/nav';
import { newsForVersion, newsTones } from '../data/news';
import type { NewsArticle } from '../data/news';
import { loaderLabels } from '../data/versions';
import type { GameLaunch, LaunchProgress } from '../hooks/useGameLaunch';

const dashboard: Variants = {
  hidden: { opacity: 0 },
  show: { opacity: 1, transition: { staggerChildren: 0.025 } },
};

const panel: Variants = {
  hidden: { opacity: 0, y: 15 },
  show: { opacity: 1, y: 0, transition: { duration: 0.18, ease: 'easeOut' } },
};

const cardStyle = 'glass-edge col-start-2 flex min-w-0 flex-col gap-4 rounded-card border border-neutral bg-panel p-6 shadow-card';

const newsCategories: Record<string, string> = {
  Update: 'bg-accent-emerald/10 text-accent-emerald',
  Event: 'bg-danger/10 text-danger',
  Patch: 'bg-ink/5 text-secondary',
};

export function Home({ account, game, version, onSignIn }: {
  account: AccountProfile | null;
  game: GameLaunch;
  version: string;
  onSignIn: () => void;
}) {
  const reduceMotion = useReducedMotion() ?? false;
  const [dismissedConflict, setDismissedConflict] = useState<LaunchProgress>();
  const [article, setArticle] = useState<NewsArticle>();
  const { instances, selectedInstance, lastPlayedInstance, instanceError, progress, launch } = game;
  const isLaunching = progress.phase === 'launching';
  const isRunning = progress.phase === 'running';
  return (
    <main className="content-scroll h-full w-full overflow-y-auto overflow-x-hidden p-8">
      <motion.div
        className="h-full"
        variants={dashboard}
        initial={reduceMotion ? false : 'hidden'}
        animate="show"
      >
        <div className="grid h-full grid-cols-[3fr_2fr] grid-rows-[auto_auto_minmax(0,1fr)] gap-6">
          <motion.div
            className="bg-glass glass-sheen relative row-span-3 flex min-h-[20rem] min-w-0 flex-col justify-between gap-10 overflow-hidden rounded-panel p-8 shadow-card"
            variants={panel}
          >
            <div className="relative">
              <span className="inline-flex rounded-pill border border-accent-emerald/10 bg-accent-emerald/10 px-3 py-1 text-xs font-semibold text-accent-emerald">
                Solace Client
              </span>
              <h1 className="mt-5 text-3xl font-semibold">{account ? `Welcome back, ${account.username}` : 'Welcome to Solace'}</h1>
              <p className="mt-3 text-secondary">{account ? 'Choose an instance to play.' : 'Browse your instances and sign in when you’re ready to play.'}</p>
            </div>

            <div className="relative">
              <section aria-labelledby="active-instance-heading" className="mb-3 flex items-center justify-between gap-2 rounded-card border border-ink/10 bg-ink/5 p-4">
                <div className="min-w-0">
                  <h2 id="active-instance-heading" className="font-sans text-xs font-semibold text-secondary">Active Instance</h2>
                  <p className="mt-1 break-words font-heading text-lg leading-tight" title={selectedInstance?.name}>
                    {selectedInstance?.name ?? (instanceError ? 'Unavailable' : instances ? 'No instance selected' : 'Loading…')}
                  </p>
                  {selectedInstance && <p className="mt-1 text-xs text-secondary">{selectedInstance.version} • {loaderLabels[selectedInstance.loader]}</p>}
                  {typeof selectedInstance?.playtimeSeconds === 'number' && (
                    <p className="mt-1 text-xs text-secondary">{formatPlaytime(selectedInstance.playtimeSeconds)}</p>
                  )}
                </div>
                <Link
                  to={navPath('instances')}
                  aria-label="Manage instances"
                  className="interactive-transition shrink-0 rounded-md border border-transparent px-2 py-1 text-sm font-semibold text-accent-emerald hover:border-ink/10 hover:bg-ink/5"
                >
                  Manage
                </Link>
              </section>
              <div className="flex">
                <PlayButton
                  isLaunching={isLaunching}
                  isRunning={isRunning}
                  readyToPlay={!account || Boolean(selectedInstance)}
                  hasStatus={Boolean(progress.message)}
                  onLaunch={() => void launch()}
                />
              </div>
              {instanceError && <p role="alert" className="mt-3 text-sm text-danger">{instanceError}</p>}
              {progress.message && (
                <p
                  id="launch-status"
                  role={progress.phase === 'error' ? 'alert' : 'status'}
                  className={`mt-3 break-words text-sm ${progress.phase === 'error' ? 'text-danger' : 'text-secondary'}`}
                >
                  {progress.message}
                </p>
              )}
            </div>
          </motion.div>

          <motion.div className={`${cardStyle} row-start-1`} variants={panel}>
            <h2 className="font-sans text-sm font-semibold text-secondary">Active Account</h2>
            <div className="flex min-w-0 items-center gap-3">
              <AccountAvatar size={40} uuid={account?.uuid} refreshKey={account?.avatarUpdatedAt} uploadedAvatar={account?.uploadedSkin?.avatar} />
              <p className="min-w-0 flex-1 truncate font-heading text-lg font-semibold">{account?.username ?? 'Not signed in'}</p>
              {account ? (
                <Link to={`${navPath('settings')}?section=account`}
                  className="interactive-transition shrink-0 rounded-md border border-transparent px-2 py-1 text-sm font-semibold text-accent-emerald hover:border-ink/10 hover:underline">
                  Manage
                </Link>
              ) : (
                <button type="button" onClick={() => onSignIn()} aria-haspopup="dialog"
                  className="interactive-transition shrink-0 rounded-md px-2 py-1 text-sm font-semibold text-accent-emerald hover:bg-ink/10">
                  Sign in
                </button>
              )}
            </div>
          </motion.div>

          <motion.div className={`${cardStyle} row-start-2`} variants={panel}>
            <h2 className="font-sans text-sm font-semibold text-secondary">Quick Launch</h2>
            {lastPlayedInstance ? (
              <div className="flex min-w-0 items-center gap-3">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-semibold text-primary" title={lastPlayedInstance.name}>{lastPlayedInstance.name}</p>
                  <p className="mt-0.5 text-xs text-secondary">{lastPlayedInstance.version} • {loaderLabels[lastPlayedInstance.loader]}</p>
                </div>
                <button
                  type="button"
                  aria-label={`Quick Play ${lastPlayedInstance.name}`}
                  aria-describedby={progress.message ? 'launch-status' : undefined}
                  disabled={isLaunching || isRunning}
                  onClick={() => void launch(lastPlayedInstance.id)}
                  className="interactive-transition inline-flex shrink-0 items-center gap-1.5 rounded-md border border-accent-emerald/25 bg-accent-emerald/10 px-2.5 py-1.5 text-sm font-semibold text-accent-emerald enabled:hover:border-accent-emerald/50 enabled:hover:bg-accent-emerald/20 disabled:opacity-50"
                >
                  <Play size={14} aria-hidden="true" /> Play
                </button>
              </div>
            ) : <p className="text-sm text-secondary">Your last played instance will appear here.</p>}
          </motion.div>
        </div>

        <motion.section className="mt-8 pb-8" aria-labelledby="latest-news" variants={panel}>
          <div className="mb-4 flex items-center gap-3">
            <h2 id="latest-news" className="text-xl">Latest News</h2>
            <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-success">
              <span aria-hidden="true" className="h-1.5 w-1.5 rounded-full bg-success " /> Live
            </span>
          </div>
          <ul className="grid grid-cols-4 gap-5">
            {newsForVersion(version).map((entry) => {
              const { id, category, title, description, image } = entry;
              return (
                <li key={id} className="min-w-0">
                  <article className="flex h-full flex-col overflow-hidden rounded-card border border-neutral bg-panel">
                    <div aria-hidden="true" className={`h-1 ${newsTones[image] ?? 'bg-subtle'}`} />
                    <div className="flex flex-1 flex-col gap-2 p-4">
                      <span className={`self-start rounded-pill px-2 py-1 text-[10px] font-bold uppercase tracking-wider ${newsCategories[category] ?? newsCategories.Patch}`}>
                        {category}
                      </span>
                      <h3 className="break-words text-lg leading-tight text-primary">{title}</h3>
                      <p className="line-clamp-2 break-words text-sm font-normal text-secondary">{description}</p>
                      <div className="mt-auto">
                        <button type="button" aria-haspopup="dialog" aria-label={`Read More: ${title}`}
                          className="interactive-transition mt-2 inline-flex items-center gap-1 rounded-sm text-sm font-semibold text-accent-emerald hover:text-primary"
                          onClick={() => setArticle(entry)}
                        >
                          Read More <ArrowRight size={14} aria-hidden="true" />
                        </button>
                      </div>
                    </div>
                  </article>
                </li>
              );
            })}
          </ul>
        </motion.section>
      </motion.div>
      <LaunchConflictModal open={progress.code === 'MULTIPLE_INSTANCES' && dismissedConflict !== progress} onDismiss={() => setDismissedConflict(progress)} />
      <NewsModal article={article} onClose={() => setArticle(undefined)} />
    </main>
  );
}

function PlayButton({ isLaunching, isRunning, readyToPlay, hasStatus, onLaunch }: {
  isLaunching: boolean;
  isRunning: boolean;
  readyToPlay: boolean;
  hasStatus: boolean;
  onLaunch: () => void;
}) {
  const disabled = isLaunching || isRunning || !readyToPlay;
  return (
    <button
      type="button"
      disabled={disabled}
      aria-busy={isLaunching}
      aria-describedby={hasStatus ? 'launch-status' : undefined}
      className="interactive-transition flex h-14 min-w-0 flex-1 items-center justify-center gap-2 rounded-md bg-accent-emerald font-heading text-lg font-semibold text-action enabled:hover:bg-accent-emerald-hover disabled:opacity-60"
      onClick={onLaunch}
    >
      {isLaunching ? <LoaderCircle size={18} className="motion-safe:animate-spin" aria-hidden="true" /> : !isRunning && <Play size={18} aria-hidden="true" />}
      {isRunning ? 'Running…' : isLaunching ? 'Launching…' : 'Play'}
    </button>
  );
}
