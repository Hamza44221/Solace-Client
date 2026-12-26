import { useEffect, useRef, useState } from 'react';
import type { SkinViewer } from 'skinview3d';
import type { AccountProfile } from '../data/account';
import type { BetaCosmetic } from '../data/betaCosmetics';
import { loadCosmeticSkin } from '../data/cosmeticSkin';
import { attachBetaAccessory } from './betaAccessory';
import { createCosmeticViewer, disposeCosmeticViewer } from './cosmeticViewer';

function previewSkin() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 64;
  const ctx = canvas.getContext('2d')!;
  const block = (color: string, x: number, y: number, w: number, h: number) => {
    ctx.fillStyle = color;
    ctx.fillRect(x, y, w, h);
  };
  block('#83634e', 0, 0, 32, 16);
  block('#bb8366', 8, 8, 16, 8);
  block('#d8a989', 10, 9, 6, 6);
  block('#282422', 8, 8, 8, 2);
  block('#382722', 10, 11, 1, 1);
  block('#382722', 13, 11, 1, 1);
  block('#2b5946', 16, 16, 24, 16);
  block('#43785e', 20, 20, 8, 12);
  block('#d2a55e', 23, 23, 2, 2);
  block('#456a4d', 40, 16, 16, 9);
  block('#ba8266', 40, 25, 16, 7);
  block('#343947', 0, 16, 16, 16);
  block('#211f25', 0, 29, 16, 3);
  block('#343947', 16, 48, 16, 16);
  block('#211f25', 16, 61, 16, 3);
  block('#456a4d', 32, 48, 16, 9);
  block('#ba8266', 32, 57, 16, 7);
  return canvas;
}

export function BetaCosmeticPreview({ item, account }: { item: BetaCosmetic; account: AccountProfile | null }) {
  const mount = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [viewer, setViewer] = useState<SkinViewer>();
  const [error, setError] = useState('');

  useEffect(() => {
    const stage = mount.current;
    const element = canvas.current;
    if (!stage || !element) return;
    const controller = new AbortController();
    let current: SkinViewer | undefined;
    let resize: ResizeObserver | undefined;
    let visibility: IntersectionObserver | undefined;
    let inView = true;
    const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => {
      if (!current) return;
      current.autoRotate = !motion.matches;
      current.renderPaused = document.hidden || !inView;
    };
    void createCosmeticViewer(element, undefined, stage.clientWidth, stage.clientHeight, true, controller.signal, 1.5)
      .then(({ viewer: created, rimLight }) => {
        if (controller.signal.aborted) {
          disposeCosmeticViewer(created);
          return;
        }
        current = created;
        rimLight.color.set('#e8ca9e');
        rimLight.intensity = 410;
        rimLight.position.set(-12, 15, -19);
        created.globalLight.intensity = 2.05;
        created.cameraLight.intensity = 160;
        created.loadSkin(previewSkin(), { model: 'default' });
        created.zoom = 0.75;
        created.autoRotateSpeed = 0.21;
        resize = new ResizeObserver(() => {
          if (stage.clientWidth && stage.clientHeight) created.setSize(stage.clientWidth, stage.clientHeight);
        });
        resize.observe(stage);
        visibility = new IntersectionObserver(([entry]) => { inView = entry.isIntersecting; update(); });
        visibility.observe(stage);
        document.addEventListener('visibilitychange', update);
        motion.addEventListener('change', update);
        update();
        setViewer(created);
      })
      .catch(() => {
        if (!controller.signal.aborted) setError('The 3D preview needs WebGL. You can still browse and equip items.');
      });

    return () => {
      controller.abort();
      resize?.disconnect();
      visibility?.disconnect();
      document.removeEventListener('visibilitychange', update);
      motion.removeEventListener('change', update);
      if (current && !current.disposed) disposeCosmeticViewer(current);
    };
  }, []);

  useEffect(() => {
    if (!viewer || viewer.disposed || !account) return;
    let active = true;
    void loadCosmeticSkin(account).then(skin => {
      if (active && !viewer.disposed) viewer.loadSkin(skin.image, { model: skin.model ?? 'auto-detect' });
    }).catch(() => {
      // The bundled preview model stays usable offline.
    });
    return () => { active = false; };
  }, [viewer, account]);

  useEffect(() => {
    if (!viewer || viewer.disposed) return;
    const asset = attachBetaAccessory(viewer, item);
    const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
    const turn = viewer.playerObject.parent?.rotation.y ?? 0;
    const angle = (item.type === 'Auras' ? 0.58 : item.type === 'Capes' ? 2.94 : 2.77) + turn;
    viewer.camera.position.setFromSphericalCoords(viewer.camera.position.length(), 1.38, angle);
    viewer.controls.update();
    let frame: number | undefined;
    let elapsed = 0;
    let last = performance.now();
    const animate = (now: number) => {
      frame = undefined;
      if (motion.matches || viewer.disposed || document.hidden) return;
      if (now - last >= 31) {
        if (!viewer.renderPaused) {
          elapsed += Math.min(0.075, (now - last) / 1000);
          asset.update(elapsed);
        }
        last = now;
      }
      frame = requestAnimationFrame(animate);
    };
    const schedule = () => {
      if (frame !== undefined) cancelAnimationFrame(frame);
      frame = undefined;
      if (!motion.matches && !document.hidden) {
        last = performance.now();
        frame = requestAnimationFrame(animate);
      }
    };
    schedule();
    motion.addEventListener('change', schedule);
    document.addEventListener('visibilitychange', schedule);
    return () => {
      if (frame !== undefined) cancelAnimationFrame(frame);
      motion.removeEventListener('change', schedule);
      document.removeEventListener('visibilitychange', schedule);
      asset.dispose();
    };
  }, [viewer, item]);

  return (
    <div ref={mount} aria-busy={!viewer && !error} className="relative h-[min(48vh,420px)] min-h-56 overflow-hidden rounded-card border border-neutral bg-[radial-gradient(ellipse_at_top,#24352b,#121b16_55%,#0b120f)]">
      <canvas ref={canvas} role="img" aria-label={`3D preview of ${item.name}`} className="absolute inset-0 size-full cursor-grab touch-none active:cursor-grabbing" />
      {!viewer && <p role="status" className="absolute inset-x-4 top-4 text-center text-sm text-secondary">{error || 'Loading the 3D preview…'}</p>}
    </div>
  );
}
