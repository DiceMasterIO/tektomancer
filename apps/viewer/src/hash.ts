/** The query part of the location hash, as in `#/cell?gx=1&gy=2`. */
export function hashQuery(): URLSearchParams {
  return new URLSearchParams(window.location.hash.split("?")[1] ?? "");
}
