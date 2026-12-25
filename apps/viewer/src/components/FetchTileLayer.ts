import L from "leaflet";
import type { ImageFetch, ImageMeta } from "../api/client.ts";

export type TileLoader = (z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageFetch>;

/**
 * A Leaflet tile layer that loads each tile with `fetch`, so the viewer can
 * read `ETag` and `X-Tektomancer-Cache` per tile, and shows it from a blob URL.
 */
export class FetchTileLayer extends L.TileLayer {
  private readonly loader: TileLoader;
  private readonly onMeta: (m: ImageMeta) => void;
  private readonly pending = new WeakMap<HTMLElement, AbortController>();

  constructor(loader: TileLoader, onMeta: (m: ImageMeta) => void, options: L.TileLayerOptions) {
    super("", options);
    this.loader = loader;
    this.onMeta = onMeta;
    this.on("tileunload", (e: L.TileEvent) => {
      this.pending.get(e.tile)?.abort();
      if (e.tile.src.startsWith("blob:")) URL.revokeObjectURL(e.tile.src);
    });
  }

  override createTile(coords: L.Coords, done: L.DoneCallback): HTMLElement {
    const img = document.createElement("img");
    img.alt = "";
    img.setAttribute("role", "presentation");
    const ctl = new AbortController();
    this.pending.set(img, ctl);
    this.loader(coords.z, coords.x, coords.y, ctl.signal).then(
      (f) => {
        this.onMeta(f);
        img.onload = () => {
          done(undefined, img);
        };
        img.onerror = () => {
          done(new Error("tile decode failed"), img);
        };
        img.src = URL.createObjectURL(f.blob);
      },
      (e: unknown) => {
        if (!ctl.signal.aborted) done(e instanceof Error ? e : new Error(String(e)), img);
      },
    );
    return img;
  }
}
