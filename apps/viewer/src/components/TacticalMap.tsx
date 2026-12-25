import L from "leaflet";
import { useEffect, useRef } from "react";
import type { ImageMeta } from "../api/client.ts";
import { unitsToSquare } from "../geo/coords.ts";
import { fitOnResize } from "../geo/fitOnResize.ts";
import { squareCrs, unitBounds } from "../geo/leafletCrs.ts";
import { squareCrsScale, type TileGeometry } from "../geo/tacticalTiles.ts";
import { gridSvg, shapesSvg } from "../render/overlaySvg.ts";
import type { OverlayShape, SquareRef } from "../render/tacticalOverlay.ts";
import { FetchTileLayer, type TileLoader } from "./FetchTileLayer.ts";

export type { SquareRef } from "../render/tacticalOverlay.ts";
export type { TileLoader } from "./FetchTileLayer.ts";

export type MapSource =
  | { kind: "tiles"; key: string; load: TileLoader }
  | { kind: "image"; key: string; url: string }
  | { kind: "none" };

/** Fixed stacking above the base image (overlayPane is 400). */
const PANES = [
  ["tektomancer-grid", 410],
  ["tektomancer-data", 420],
  ["tektomancer-marks", 430],
] as const;

export interface TacticalMapProps {
  /** Layout size in squares. */
  width: number;
  height: number;
  /** Pyramid geometry; fixes the CRS so zoom z shows the server's tiles 1:1. */
  geometry: TileGeometry;
  source: MapSource;
  grid: boolean;
  /** Overlays under the pointer shapes (rules layers, edit marks). */
  overlay?: readonly OverlayShape[];
  /** Pointer-level marks: the pinned square and the hovered square's walls. */
  marks?: readonly OverlayShape[];
  onHover?: (sq: SquareRef | null) => void;
  onClick?: (sq: SquareRef | null) => void;
  onImageMeta?: (m: ImageMeta) => void;
  onSourceError?: (message: string) => void;
  testId?: string;
}

/** A Leaflet map in square units (CRS.Simple) showing tiles or one image. */
export function TacticalMap(props: TacticalMapProps) {
  const { width, height, geometry, source, grid, overlay, marks } = props;
  const el = useRef<HTMLDivElement>(null);
  const mapRef = useRef<L.Map | null>(null);
  const cb = useRef(props);
  useEffect(() => {
    cb.current = props;
  });

  const scale = squareCrsScale(geometry);
  const maxZoom = geometry.max_zoom;

  // The map itself: rebuilt when the layout size or the pyramid changes.
  useEffect(() => {
    const node = el.current;
    if (!node) return;
    const bounds = unitBounds(0, 0, width, height);
    const map = L.map(node, {
      crs: squareCrs(scale),
      minZoom: -1,
      maxZoom: maxZoom + 2,
      zoomSnap: 0.25,
      attributionControl: false,
      maxBounds: bounds.pad(0.5),
    });
    for (const [pane, z] of PANES) {
      const p = map.createPane(pane);
      p.style.zIndex = String(z);
      p.style.pointerEvents = "none";
    }
    map.fitBounds(bounds);
    const stopResize = fitOnResize(map, node, bounds);
    const toSquare = (ll: L.LatLng) => unitsToSquare(width, height, ll.lng, ll.lat);
    map.on("mousemove", (e: L.LeafletMouseEvent) => {
      cb.current.onHover?.(toSquare(e.latlng));
    });
    map.on("mouseout", () => {
      cb.current.onHover?.(null);
    });
    map.on("click", (e: L.LeafletMouseEvent) => {
      cb.current.onClick?.(toSquare(e.latlng));
    });
    mapRef.current = map;
    // Dev-only handle for poking at the map from the console or a test driver.
    if (import.meta.env.DEV) (node as HTMLDivElement & { tektomancerMap?: L.Map }).tektomancerMap = map;
    return () => {
      stopResize();
      map.remove();
      mapRef.current = null;
    };
  }, [width, height, scale, maxZoom]);

  // Base layer: the WebP pyramid, or one image.
  const sourceKey = source.kind === "none" ? "none" : `${source.kind}:${source.key}`;
  useEffect(() => {
    const map = mapRef.current;
    if (!map || source.kind === "none") return;
    const bounds = unitBounds(0, 0, width, height);
    let layer: L.Layer;
    if (source.kind === "tiles") {
      let failed = false;
      const tiles = new FetchTileLayer(
        source.load,
        (m) => {
          cb.current.onImageMeta?.(m);
        },
        {
          tileSize: geometry.tile_px,
          minZoom: -1,
          minNativeZoom: 0,
          maxNativeZoom: geometry.max_zoom,
          maxZoom: geometry.max_zoom + 2,
          noWrap: true,
          bounds,
        },
      );
      tiles.on("tileerror", (e: L.TileErrorEvent) => {
        if (failed) return;
        failed = true;
        cb.current.onSourceError?.(`tile ${e.coords.z}/${e.coords.x}/${e.coords.y} failed: ${e.error.message}`);
      });
      layer = tiles;
    } else {
      layer = L.imageOverlay(source.url, bounds, { interactive: false }).on("error", () => {
        cb.current.onSourceError?.("image failed to load");
      });
    }
    layer.addTo(map);
    return () => {
      layer.remove();
    };
    // sourceKey stands in for `source`, whose identity changes every render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sourceKey, width, height, geometry.tile_px, geometry.max_zoom, scale, maxZoom]);

  // Browser-side 5-ft grid.
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !grid) return;
    const layer = L.svgOverlay(gridSvg(width, height), unitBounds(0, 0, width, height), {
      interactive: false,
      pane: "tektomancer-grid",
    });
    layer.addTo(map);
    return () => {
      layer.remove();
    };
  }, [grid, width, height, scale, maxZoom]);

  // Data overlays, then pointer marks on top.
  useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    const bounds = unitBounds(0, 0, width, height);
    const layers: L.Layer[] = [];
    for (const [shapes, pane] of [
      [overlay, "tektomancer-data"],
      [marks, "tektomancer-marks"],
    ] as const) {
      if (shapes && shapes.length > 0) layers.push(L.svgOverlay(shapesSvg(width, height, shapes), bounds, { interactive: false, pane }).addTo(map));
    }
    return () => {
      for (const l of layers) l.remove();
    };
  }, [overlay, marks, width, height, scale, maxZoom]);

  return <div ref={el} className="map tactical-map" data-testid={props.testId ?? "tactical-map"} />;
}
