// The SVG elements TacticalMap lays over its base image: the 5-ft grid and the
// overlay shapes, both in square units.

import type { OverlayShape } from "./tacticalOverlay.ts";

const SVG_NS = "http://www.w3.org/2000/svg";

function svgEl<K extends keyof SVGElementTagNameMap>(name: K, attrs: Record<string, string | number>): SVGElementTagNameMap[K] {
  const el = document.createElementNS(SVG_NS, name);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  return el;
}

function squareSvg(width: number, height: number): SVGSVGElement {
  return svgEl("svg", { viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none" });
}

export function gridSvg(width: number, height: number): SVGSVGElement {
  const svg = squareSvg(width, height);
  let d = "";
  for (let x = 0; x <= width; x++) d += `M${x} 0V${height}`;
  for (let y = 0; y <= height; y++) d += `M0 ${y}H${width}`;
  svg.appendChild(svgEl("path", { d, stroke: "rgba(0,0,0,0.5)", "stroke-width": 1, "vector-effect": "non-scaling-stroke", fill: "none" }));
  return svg;
}

let patternSeq = 0;

export function shapesSvg(width: number, height: number, shapes: readonly OverlayShape[]): SVGSVGElement {
  const svg = squareSvg(width, height);
  const id = `hatch-${++patternSeq}`;
  if (shapes.some((s) => s.kind === "rect" && s.hatch)) {
    const defs = svgEl("defs", {});
    const pat = svgEl("pattern", { id, patternUnits: "userSpaceOnUse", width: 0.25, height: 0.25, patternTransform: "rotate(45)" });
    pat.appendChild(svgEl("rect", { width: 0.25, height: 0.25, fill: "rgba(120, 72, 20, 0.18)" }));
    pat.appendChild(svgEl("line", { x1: 0, y1: 0, x2: 0, y2: 0.25, stroke: "rgba(92, 52, 8, 0.85)", "stroke-width": 0.06 }));
    defs.appendChild(pat);
    svg.appendChild(defs);
  }
  for (const s of shapes) {
    if (s.kind === "rect") {
      svg.appendChild(
        svgEl("rect", {
          x: s.x,
          y: s.y,
          width: s.w,
          height: s.h,
          fill: s.hatch ? `url(#${id})` : (s.fill ?? "none"),
          stroke: s.stroke ?? "none",
          "stroke-width": s.strokeWidth ?? 0,
          "vector-effect": "non-scaling-stroke",
        }),
      );
    } else {
      svg.appendChild(
        svgEl("line", { x1: s.x1, y1: s.y1, x2: s.x2, y2: s.y2, stroke: s.stroke, "stroke-width": s.strokeWidth, "stroke-linecap": "round", "vector-effect": "non-scaling-stroke" }),
      );
    }
  }
  return svg;
}
