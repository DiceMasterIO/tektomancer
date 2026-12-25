import { FIELDS, LAKE, rgbCss, SEA, type FieldName, type Legend, type Rgb } from "../render/heatmap.ts";

function Swatch({ colour, label }: { colour: Rgb; label: string }) {
  return (
    <span className="swatch">
      <i style={{ background: rgbCss(colour) }} />
      {label}
    </span>
  );
}

/** The heatmap's key: cover categories, or the colour ramp with its range. */
export function LegendBar({ legend, field }: { legend: Legend; field: FieldName }) {
  if (legend.kind === "categories") {
    return (
      <div className="legend">
        {legend.categories?.map((c) => (
          <Swatch key={c.label} colour={c.colour} label={c.label} />
        ))}
        <Swatch colour={SEA} label="sea" />
      </div>
    );
  }
  const stops = legend.stops ?? [];
  const gradient = `linear-gradient(to right, ${stops.map(rgbCss).join(", ")})`;
  const unit = FIELDS[field].unit;
  return (
    <div className="legend">
      <span>
        {legend.min?.toFixed(1)} {unit}
      </span>
      <span className="gradient" style={{ background: gradient }} />
      <span>
        {legend.max?.toFixed(1)} {unit}
      </span>
      <Swatch colour={SEA} label="sea" />
      <Swatch colour={LAKE} label="lake" />
    </div>
  );
}
