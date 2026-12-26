import { invoke } from '@tauri-apps/api/core';
import { ChevronLeft, ChevronRight, Download, Package, Search } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { Instance } from '../data/instances';

export type ProjectType = 'mod' | 'resourcepack' | 'shader';
export type ModrinthProject = {
  id: string;
  slug: string;
  title: string;
  description: string;
  icon_url: string | null;
  downloads: number;
};

export const projectLabels: Record<ProjectType, string> = {
  mod: 'Mods',
  resourcepack: 'Resource Packs',
  shader: 'Shaders',
};

type SearchPage = { hits: ModrinthProject[]; totalHits: number; pageSize: number };
const pageButton = 'interactive-transition inline-flex items-center gap-1 rounded-md border border-ink/10 bg-ink/5 px-3 py-2 text-sm font-semibold text-primary enabled:hover:border-ink/20 enabled:hover:bg-ink/10 disabled:opacity-50';

export function ModrinthStore({ instance, projectType, gameBusy, onDownload }: {
  instance: Instance;
  projectType: ProjectType;
  gameBusy: boolean;
  onDownload: (project: ModrinthProject) => void;
}) {
  const [query, setQuery] = useState('');
  const [page, setPage] = useState<(SearchPage & { query: string; offset: number }) | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const request = useRef(0);
  const resultsSummary = useRef<HTMLParagraphElement>(null);
  const vanillaMods = projectType === 'mod' && instance.loader === 'vanilla';
  const { version, loader } = instance;

  const search = useCallback(async (text: string, offset = 0, paging = false) => {
    const id = ++request.current;
    setLoading(true);
    setError('');
    if (!paging) setPage(null);
    try {
      const result = await invoke<SearchPage>('search_modrinth', { query: text, projectType, version, loader, offset });
      if (id === request.current) {
        setPage({ ...result, query: text, offset });
        if (paging) resultsSummary.current?.focus();
      }
    } catch (failure) {
      if (id === request.current) setError(typeof failure === 'string' ? failure : 'Could not search Modrinth.');
    } finally {
      if (id === request.current) setLoading(false);
    }
  }, [loader, projectType, version]);

  useEffect(() => {
    if (vanillaMods) {
      setLoading(false);
      return;
    }
    void search('');
    return () => { request.current += 1; };
  }, [search, vanillaMods]);

  const projects = page?.hits ?? [];

  return (
    <section className="mt-6" aria-label={`Browse ${projectLabels[projectType]}`}>
      <form role="search" onSubmit={(event) => { event.preventDefault(); void search(query); }} className="flex items-center gap-3">
        <label className="relative min-w-0 flex-1">
          <span className="sr-only">Search {projectLabels[projectType]}</span>
          <Search size={17} aria-hidden="true" className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-secondary" />
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={`Search ${projectLabels[projectType].toLowerCase()} on Modrinth`}
            disabled={vanillaMods}
            className="interactive-transition h-10 w-full rounded-md border border-ink/10 bg-ink/5 pl-10 pr-3 text-sm text-primary placeholder:text-secondary enabled:hover:border-ink/20 disabled:opacity-50"
          />
        </label>
        <button type="submit" disabled={vanillaMods} className="interactive-transition h-10 rounded-md border border-accent-emerald/40 bg-accent-emerald/10 px-4 text-sm font-semibold text-accent-emerald enabled:hover:border-accent-emerald/70 enabled:hover:bg-accent-emerald/20 disabled:opacity-50">
          Search
        </button>
      </form>

      {projectType === 'shader' && <p className="mt-3 text-sm text-secondary">To use a shader pack in-game, install a compatible shader loader such as {loader === 'fabric' || loader === 'neoforge' ? 'Iris' : 'OptiFine'}.</p>}
      {gameBusy && <p className="mt-3 text-sm text-secondary">Close Minecraft to install projects.</p>}
      {error && <p role="alert" className="mt-5 text-sm text-danger">{error}</p>}
      {loading && <p role="status" className="mt-6 text-sm text-secondary">Loading projects from Modrinth…</p>}
      {!loading && !error && projects.length === 0 && (
        <p role="status" className="mt-6 text-sm text-secondary">{vanillaMods ? 'Set a modded instance as active on the Instances tab to browse mods.' : 'No projects found for this page.'}</p>
      )}
      {page && (
        <p ref={resultsSummary} tabIndex={-1} aria-live="polite" className="mt-6 text-sm text-secondary">
          {projects.length > 0 && `${(page.offset + 1).toLocaleString()}–${(page.offset + projects.length).toLocaleString()} of ${page.totalHits.toLocaleString()} projects`}
        </p>
      )}

      {projects.length > 0 && (
        <ul className="mt-3 grid grid-cols-2 gap-4 xl:grid-cols-3" aria-busy={loading}>
          {projects.map((project) => (
            <li key={project.id} className="bg-glass interactive-transition flex min-w-0 flex-col gap-3 rounded-card p-4 shadow-card">
              <div className="flex min-w-0 items-center gap-3">
                <div className="relative grid size-10 shrink-0 place-items-center overflow-hidden rounded-md bg-ink/5 text-secondary">
                  <Package size={19} aria-hidden="true" />
                  {project.icon_url && (
                    <img src={project.icon_url} alt="" loading="lazy" onError={(event) => { event.currentTarget.hidden = true; }} className="absolute inset-0 size-full rounded-md bg-panel object-cover" />
                  )}
                </div>
                <h2 title={project.title} className="truncate text-base font-semibold text-primary">{project.title}</h2>
              </div>
              <p className="line-clamp-2 min-h-10 break-words text-sm leading-5 text-secondary">{project.description}</p>
              <button
                type="button"
                aria-label={`Download ${project.title}`}
                disabled={gameBusy || loading}
                onClick={() => onDownload(project)}
                className="interactive-transition mt-auto inline-flex h-9 self-start items-center gap-2 rounded-md border border-ink/10 bg-ink/5 px-3 text-sm font-semibold text-primary enabled:hover:border-ink/20 enabled:hover:bg-ink/10 disabled:opacity-50"
              >
                <Download size={15} aria-hidden="true" /> Download
              </button>
            </li>
          ))}
        </ul>
      )}
      {page && (projects.length > 0 || page.offset > 0) && (
        <nav className="mt-6 flex items-center justify-between gap-3" aria-label="Modrinth result pages">
          <button type="button" className={pageButton} disabled={loading || page.offset === 0} onClick={() => void search(page.query, Math.max(0, page.offset - page.pageSize), true)}>
            <ChevronLeft size={16} aria-hidden="true" /> Previous
          </button>
          <span className="text-sm text-secondary">Page {Math.floor(page.offset / page.pageSize) + 1}</span>
          <button type="button" className={pageButton} disabled={loading || page.offset + page.pageSize >= page.totalHits} onClick={() => void search(page.query, page.offset + page.pageSize, true)}>
            Next <ChevronRight size={16} aria-hidden="true" />
          </button>
        </nav>
      )}
    </section>
  );
}
