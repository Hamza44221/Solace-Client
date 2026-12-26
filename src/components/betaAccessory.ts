import {
  AdditiveBlending, BufferAttribute, BufferGeometry, CanvasTexture, Color, DoubleSide, ExtrudeGeometry,
  Group, LinearFilter, Mesh, MeshBasicMaterial, MeshStandardMaterial, Points, PointsMaterial,
  RepeatWrapping, RingGeometry, Shape, SRGBColorSpace,
} from 'three';
import type { SkinViewer } from 'skinview3d';
import type { BetaCosmetic } from '../data/betaCosmetics';

type Accessory = { root: Group; update: (seconds: number) => void; textures?: CanvasTexture[] };

function cape(item: BetaCosmetic): Accessory {
  const surface = document.createElement('canvas');
  surface.width = 128;
  surface.height = 180;
  const paint = surface.getContext('2d')!;
  const weave = paint.createLinearGradient(0, 0, surface.width, 0);
  weave.addColorStop(0, '#08100e');
  weave.addColorStop(0.18, item.color);
  weave.addColorStop(0.51, '#111d22');
  weave.addColorStop(0.82, item.color);
  weave.addColorStop(1, '#08100e');
  paint.fillStyle = weave;
  paint.fillRect(0, 0, 128, 180);
  paint.fillStyle = item.highlight;
  paint.globalAlpha = 0.67;
  paint.fillRect(6, 0, 2, 180);
  paint.fillRect(120, 0, 2, 180);
  for (let i = 0; i < 38; i++) {
    const x = 11 + ((i * 71 + 23) % 106);
    const y = (i * 59) % 180;
    paint.globalAlpha = 0.28 + (i % 5) * 0.13;
    paint.fillRect(x - (i % 7 === 0 ? 1 : 0), y, i % 7 === 0 ? 4 : 2, 2);
    if (i % 7 === 0) paint.fillRect(x, y - 1, 2, 4);
  }
  const map = new CanvasTexture(surface);
  map.colorSpace = SRGBColorSpace;
  map.wrapT = RepeatWrapping;
  map.minFilter = LinearFilter;

  // The layered shape wraps across the shoulders and bends away at its hem.
  const outline = new Shape();
  outline.moveTo(-4.55, 0);
  outline.quadraticCurveTo(0, 0.65, 4.55, 0);
  outline.bezierCurveTo(4.15, -3, 5.2, -11.5, 5.35, -15.1);
  outline.quadraticCurveTo(0, -16.5, -5.35, -15.1);
  outline.bezierCurveTo(-5.2, -11.5, -4.15, -3, -4.55, 0);
  const geometry = new ExtrudeGeometry(outline, { depth: 0.32, bevelEnabled: true, bevelThickness: 0.12, bevelSize: 0.12, bevelSegments: 2, curveSegments: 10 });
  const pos = geometry.attributes.position;
  const uv = geometry.attributes.uv;
  for (let i = 0; i < pos.count; i++) {
    const x = pos.getX(i);
    const y = pos.getY(i);
    const length = Math.min(1, Math.max(0, -y / 16));
    pos.setZ(i, pos.getZ(i) - Math.pow(length, 1.7) * 3.5 - (1 - length) * x * x * 0.048 + Math.sin(x * 0.68) * length * 0.34);
    uv.setXY(i, 0.5 + x / 11.1, 0.99 + y / 17);
  }
  geometry.computeVertexNormals();
  const cloth = new MeshStandardMaterial({
    map, color: '#ffffff', roughness: 0.62, metalness: 0.12,
    emissive: item.highlight, emissiveMap: map, emissiveIntensity: 0.29, side: DoubleSide,
  });
  const edge = new MeshStandardMaterial({ color: item.highlight, roughness: 0.44, metalness: 0.33 });
  const root = new Group();
  root.position.set(0, 5.2, -2.9);
  root.add(new Mesh(geometry, [cloth, edge]));
  return { root, textures: [map], update: seconds => { map.offset.y = (seconds * 0.14) % 1; } };
}

const feathers = [
  [1.6, 2.5, 9.4, 7.0], [2.6, 1.4, 11.3, 3.5], [3.0, 0.3, 12.3, 0.2],
  [2.6, -0.7, 11, -2.6], [1.8, -1.6, 8.8, -5.0], [1.0, -2.8, 6.2, -6.2],
] as const;

function feather(x: number, y: number, tipX: number, tipY: number, size: number) {
  const shape = new Shape();
  shape.moveTo(x, y);
  shape.bezierCurveTo(x + 3.3, y + size, tipX - 2, tipY + size, tipX, tipY);
  shape.quadraticCurveTo(tipX - 1.0, tipY - size * 0.9, tipX - 3.8, tipY - size * 0.55);
  shape.quadraticCurveTo(x + 2.3, y - size * 0.65, x, y);
  return new ExtrudeGeometry(shape, { depth: 0.44, bevelEnabled: true, bevelSegments: 2, bevelSize: 0.1, bevelThickness: 0.11, curveSegments: 7 });
}

function wings(item: BetaCosmetic): Accessory {
  const root = new Group();
  const base = new Color(item.color);
  const light = new Color(item.highlight);
  const wings = [-1, 1].map(sign => {
    const hinge = new Group();
    const mirrored = new Group();
    mirrored.scale.x = sign;
    hinge.add(mirrored);
    hinge.position.set(sign * 2.4, 4.6, -3.1);
    feathers.forEach(([x, y, tipX, tipY], index) => {
      const shade = base.clone().lerp(light, 0.19 + index * 0.083);
      const face = new MeshStandardMaterial({ color: shade, metalness: 0.38, roughness: 0.35, emissive: shade, emissiveIntensity: 0.12 });
      const edge = new MeshStandardMaterial({ color: light, metalness: 0.37, roughness: 0.36 });
      const quill = new Mesh(feather(x, y, tipX, tipY, 1.05), [face, edge]);
      quill.position.z = -index * 0.22;
      mirrored.add(quill);
    });
    const ridge = new Mesh(feather(0, -2.7, 8.8, 6.5, 1.35), new MeshStandardMaterial({
      color: light, emissive: base, emissiveIntensity: 0.17, metalness: 0.5, roughness: 0.3,
    }));
    ridge.position.z = 0.6;
    mirrored.add(ridge);
    root.add(hinge);
    return { hinge, sign };
  });
  return { root, update: seconds => {
    for (const { hinge, sign } of wings) {
      hinge.rotation.y = sign * (0.24 + Math.sin(seconds * 1.85) * 0.13);
      hinge.rotation.z = sign * Math.sin(seconds * 1.85 + 0.35) * 0.055;
    }
  } };
}

function glowMap() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 32;
  const context = canvas.getContext('2d')!;
  const glow = context.createRadialGradient(16, 16, 0, 16, 16, 16);
  glow.addColorStop(0, 'rgba(255,255,255,1)');
  glow.addColorStop(0.28, 'rgba(255,255,255,0.87)');
  glow.addColorStop(1, 'rgba(255,255,255,0)');
  context.fillStyle = glow;
  context.fillRect(0, 0, 32, 32);
  return new CanvasTexture(canvas);
}

function aura(item: BetaCosmetic): Accessory {
  const root = new Group();
  const cool = item.id === 'frost';
  const glyph = glowMap();
  const count = 96;
  const coords = new Float32Array(count * 3);
  const colors = new Float32Array(count * 3);
  const from = new Color(item.color);
  const to = new Color(item.highlight);
  const geometry = new BufferGeometry();
  for (let i = 0; i < count; i++) from.clone().lerp(to, (i % 11) / 10).toArray(colors, i * 3);
  geometry.setAttribute('position', new BufferAttribute(coords, 3));
  geometry.setAttribute('color', new BufferAttribute(colors, 3));
  const dots = new Points(geometry, new PointsMaterial({
    map: glyph, size: 0.74, vertexColors: true, transparent: true, opacity: 0.95, blending: AdditiveBlending, depthWrite: false,
  }));
  dots.frustumCulled = false;
  root.add(dots);
  const ringMaterial = new MeshBasicMaterial({
    color: item.highlight, transparent: true, opacity: 0.52, blending: AdditiveBlending, depthWrite: false, side: DoubleSide,
  });
  const ring = new Mesh(new RingGeometry(6.25, 6.62, 48), ringMaterial);
  ring.rotation.x = -Math.PI / 2;
  ring.position.y = -17.4;
  root.add(ring);
  const fine = new Mesh(new RingGeometry(7.28, 7.37, 48), ringMaterial);
  fine.rotation.x = ring.rotation.x;
  fine.position.y = ring.position.y + 0.02;
  root.add(fine);
  return { root, textures: [glyph], update: seconds => {
    for (let i = 0; i < count; i++) {
      const phase = (i * 0.61803 + seconds * (cool ? 0.15 : 0.27) * (0.75 + (i % 7) * 0.09)) % 1;
      const angle = i * 2.39996 + seconds * (cool ? 1.15 : 0.45) + phase * (cool ? 3.8 : 1.3);
      const radius = 4.9 + (i % 13) * 0.26 + Math.sin(phase * Math.PI) * 0.8;
      coords[i * 3] = Math.cos(angle) * radius;
      coords[i * 3 + 1] = -17.3 + phase * (cool ? 12.5 : 22);
      coords[i * 3 + 2] = Math.sin(angle) * radius;
    }
    geometry.attributes.position.needsUpdate = true;
    const beat = Math.sin(seconds * 2.1) * 0.5 + 0.5;
    ring.scale.setScalar(0.96 + beat * 0.11);
    fine.scale.setScalar(1.03 + beat * 0.12);
    ringMaterial.opacity = 0.36 + beat * 0.36;
  } };
}

export function attachBetaAccessory(viewer: SkinViewer, item: BetaCosmetic) {
  const asset = item.type === 'Capes' ? cape(item) : item.type === 'Wings' ? wings(item) : aura(item);
  viewer.playerObject.add(asset.root);
  asset.update(0);
  return {
    update: asset.update,
    dispose() {
      viewer.playerObject.remove(asset.root);
      const disposed = new Set<object>();
      asset.root.traverse(object => {
        if (!(object instanceof Mesh || object instanceof Points)) return;
        object.geometry.dispose();
        for (const material of Array.isArray(object.material) ? object.material : [object.material]) {
          if (!disposed.has(material)) { material.dispose(); disposed.add(material); }
        }
      });
      asset.textures?.forEach(texture => texture.dispose());
    },
  };
}
