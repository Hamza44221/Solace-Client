import type { SkinViewer } from 'skinview3d';
import { PointLight } from 'three';
import type { CosmeticSkin } from '../data/cosmeticSkin';

export async function createCosmeticViewer(canvas: HTMLCanvasElement, skin: CosmeticSkin | undefined, width: number, height: number, interactive: boolean, signal: AbortSignal, maxPixelRatio = 2) {
  const { SkinViewer } = await import('skinview3d');
  signal.throwIfAborted();
  const viewer = new SkinViewer({
    canvas, width, height, skin: skin?.image, model: skin?.model,
    pixelRatio: interactive ? Math.min(window.devicePixelRatio, maxPixelRatio) : 1,
    enableControls: interactive,
    renderPaused: true,
  });
  const rimLight = new PointLight('#ffffff', 245, 90);
  rimLight.position.set(-13, 16, -13);
  viewer.globalLight.intensity = 1.55;
  viewer.cameraLight.intensity = 120;
  viewer.scene.add(rimLight);
  return { viewer, rimLight };
}

export function disposeCosmeticViewer(viewer: SkinViewer) {
  viewer.composer.dispose();
  viewer.dispose();
  viewer.renderer.forceContextLoss();
}
