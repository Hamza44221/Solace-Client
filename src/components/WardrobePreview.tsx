import { LoaderCircle } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { SkinViewer } from 'skinview3d';
import type { AccountProfile } from '../data/account';
import { loadCosmeticImage, loadCosmeticSkin } from '../data/cosmeticSkin';
import { createCosmeticViewer, disposeCosmeticViewer } from './cosmeticViewer';

export function WardrobePreview({ account, officialCape, showBack, previewModel }: {
  account: AccountProfile;
  officialCape?: { name: string; url?: string };
  showBack: boolean;
  previewModel?: 'slim' | 'default';
}) {
  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [viewer, setViewer] = useState<SkinViewer>();
  const [skinName, setSkinName] = useState('');
  const [loadingSkin, setLoadingSkin] = useState(true);
  const [appliedCape, setAppliedCape] = useState('');
  const [loadingCape, setLoadingCape] = useState(false);
  const [skinError, setSkinError] = useState('');
  const [capeError, setCapeError] = useState('');
  const { url: capeUrl, name: capeName } = officialCape ?? {};

  useEffect(() => {
    const element = canvas.current;
    const container = stage.current;
    if (!element || !container) return;
    const controller = new AbortController();
    const media = window.matchMedia('(prefers-reduced-motion: reduce)');
    let scene: SkinViewer | undefined;
    let observer: ResizeObserver | undefined;
    const setMotion = () => {
      if (!scene) return;
      scene.autoRotate = !media.matches;
    };

    void createCosmeticViewer(element, undefined, container.clientWidth, container.clientHeight, true, controller.signal)
      .then(({ viewer: ready }) => {
        if (controller.signal.aborted) {
          disposeCosmeticViewer(ready);
          return;
        }
        scene = ready;
        scene.zoom = 0.82;
        scene.camera.position.setFromSphericalCoords(scene.camera.position.length(), 1.43, 0.42);
        scene.controls.update();
        scene.autoRotateSpeed = 0.32;
        setMotion();
        media.addEventListener('change', setMotion);
        scene.renderPaused = false;
        observer = new ResizeObserver(() => {
          if (container.clientWidth > 0 && container.clientHeight > 0) ready.setSize(container.clientWidth, container.clientHeight);
        });
        observer.observe(container);
        setViewer(ready);
      }).catch(() => {
        if (!controller.signal.aborted) {
          setSkinError('3D preview unavailable.');
          setLoadingSkin(false);
        }
      });

    return () => {
      controller.abort();
      media.removeEventListener('change', setMotion);
      observer?.disconnect();
      if (scene) disposeCosmeticViewer(scene);
    };
  }, []);

  useEffect(() => {
    if (!viewer) return;
    let active = true;
    setLoadingSkin(true);
    setSkinError('');
    void loadCosmeticSkin(account).then(async (skin) => {
      if (!active) return;
      await viewer.loadSkin(skin.image, { model: previewModel ?? skin.model ?? 'auto-detect' });
      if (active) setSkinName(skin.username);
    }).catch(() => {
      if (active) setSkinError('Could not load the Minecraft skin.');
    }).finally(() => {
      if (active) setLoadingSkin(false);
    });
    return () => { active = false; };
  }, [account, previewModel, viewer]);

  useEffect(() => {
    if (!viewer) return;
    setAppliedCape('');
    setCapeError('');
    setLoadingCape(Boolean(capeUrl));
    if (!capeUrl) {
      if (capeName) setCapeError('This cape’s texture is unavailable.');
      return;
    }
    let active = true;
    void loadCosmeticImage(capeUrl).then((image) => {
      if (!active) return;
      viewer.loadCape(image);
      if (showBack) {
        const angle = 2.65 + (viewer.playerObject.parent?.rotation.y ?? 0);
        viewer.camera.position.setFromSphericalCoords(viewer.camera.position.length(), 1.43, angle);
        viewer.controls.update();
      }
      setAppliedCape(capeName ?? '');
    }).catch(() => {
      if (active) setCapeError('Could not load the official cape preview.');
    }).finally(() => {
      if (active) setLoadingCape(false);
    });
    return () => {
      active = false;
      if (!viewer.disposed) viewer.loadCape(null);
    };
  }, [capeName, capeUrl, showBack, viewer]);

  return (
    <section className="bg-glass min-w-0 rounded-panel p-5 shadow-card" aria-labelledby="wardrobe-preview">
      <header className="mb-4 flex items-baseline justify-between gap-3">
        <h2 id="wardrobe-preview" className="text-xl">Player preview</h2>
        <p className="truncate text-sm text-secondary" title={skinName || account.username}>{skinName || account.username}</p>
      </header>
      <div ref={stage} aria-busy={loadingSkin || loadingCape} className="relative h-[min(58vh,480px)] overflow-hidden rounded-card border border-neutral bg-panel-elevated">
        <canvas ref={canvas} role="img" aria-hidden={!skinName} aria-label={`${skinName || account.username} in the 3D preview${appliedCape ? ` wearing ${appliedCape}` : ''}`} className={`absolute inset-0 ${skinName ? 'cursor-grab active:cursor-grabbing' : 'invisible'}`} />
        {loadingSkin && (
          <p role="status" className="pointer-events-none absolute inset-x-3 top-3 flex items-center justify-center gap-2 text-sm font-semibold text-secondary">
            <LoaderCircle size={16} className="motion-safe:animate-spin" aria-hidden="true" /> Loading Minecraft skin…
          </p>
        )}
        {skinError && <p role="status" className="absolute inset-x-3 top-3 text-center text-sm text-danger">{skinError}</p>}
        <div className="pointer-events-none absolute inset-x-3 bottom-3 text-center text-xs text-secondary">
          {capeError ? <p role="status" className="text-danger">{capeError}</p> : loadingCape ? <p role="status">Loading official cape…</p> : (
            appliedCape && <p className="inline-block rounded-pill bg-window/75 px-3 py-1.5 text-primary">{appliedCape}</p>
          )}
        </div>
      </div>
      <p className="mt-3 text-xs text-secondary">Drag to rotate · Scroll to zoom</p>
    </section>
  );
}
