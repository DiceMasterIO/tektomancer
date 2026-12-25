// The area view's river and lake overlay, painted on a canvas above the heatmap.

import type { AreaLakes, AreaRivers } from "@tektomancer";

/** Where the area's north-west cell is, and how many canvas pixels a cell takes. */
export interface CellCanvas {
  gx0: number;
  gy0: number;
  scale: number;
}

export function paintLakes(ctx: CanvasRenderingContext2D, lakes: AreaLakes, { gx0, gy0, scale: s }: CellCanvas): void {
  ctx.fillStyle = "rgba(40, 110, 200, 0.85)";
  for (const lake of lakes.lakes) {
    for (const [gx, gy] of lake.cells) ctx.fillRect((gx - gx0) * s, (gy - gy0) * s, s, s);
  }
}

export function paintRivers(ctx: CanvasRenderingContext2D, rivers: AreaRivers, { gx0, gy0, scale: s }: CellCanvas): void {
  ctx.strokeStyle = "rgba(20, 90, 220, 0.95)";
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  for (const r of rivers.rivers) {
    const pts = r.course;
    const first = pts[0];
    if (!first) continue;
    ctx.lineWidth = (0.7 + 0.3 * Math.min(8, r.order)) * s;
    ctx.beginPath();
    ctx.moveTo((first[0] - gx0 + 0.5) * s, (first[1] - gy0 + 0.5) * s);
    if (pts.length === 1) ctx.lineTo((first[0] - gx0 + 0.5) * s + 0.1, (first[1] - gy0 + 0.5) * s);
    for (const [gx, gy] of pts.slice(1)) ctx.lineTo((gx - gx0 + 0.5) * s, (gy - gy0 + 0.5) * s);
    ctx.stroke();
  }
}
