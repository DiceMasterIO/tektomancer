import { useEffect, useState } from "react";

/**
 * Hands `request`'s outcome to `onOk` or `onError` only while `signal` is
 * live. A response that resolves just before its request is aborted would
 * otherwise show the previous selection until the next one lands (review
 * round 1 #19).
 */
export function whileLive<T>(
  signal: AbortSignal | undefined,
  request: Promise<T>,
  onOk: (value: T) => void,
  onError: (error: unknown) => void = () => undefined,
): void {
  request.then(
    (value) => {
      if (!signal?.aborted) onOk(value);
    },
    (error: unknown) => {
      if (!signal?.aborted) onError(error);
    },
  );
}

/** Starts `load` now and reports it through {@link whileLive}; the returned cleanup aborts it. */
export function loadWhileLive<T>(
  load: (signal: AbortSignal) => Promise<T>,
  onOk: (value: T) => void,
  onError?: (error: unknown) => void,
): () => void {
  const ctl = new AbortController();
  whileLive(ctl.signal, load(ctl.signal), onOk, onError);
  return () => {
    ctl.abort();
  };
}

/** {@link loadWhileLive} for an image, shown from a blob URL that the cleanup also revokes. */
export function loadImageUrl<T extends { blob: Blob }>(
  load: (signal: AbortSignal) => Promise<T>,
  onUrl: (url: string, image: T) => void,
  onError: (error: unknown) => void,
): () => void {
  let url: string | null = null;
  const abort = loadWhileLive(
    load,
    (image) => {
      url = URL.createObjectURL(image.blob);
      onUrl(url, image);
    },
    onError,
  );
  return () => {
    abort();
    if (url) URL.revokeObjectURL(url);
  };
}

export type Async<T> =
  | { state: "loading" }
  | { state: "ok"; value: T }
  | { state: "error"; error: unknown };

function sameDeps(a: readonly unknown[], b: readonly unknown[]): boolean {
  return a.length === b.length && a.every((v, i) => Object.is(v, b[i]));
}

/**
 * Runs `load` whenever `deps` change, aborting the previous run. A result is
 * only reported for the deps it was loaded with, so a change reads as loading.
 */
export function useAsync<T>(load: (signal: AbortSignal) => Promise<T>, deps: readonly unknown[]): Async<T> {
  const [settled, setSettled] = useState<{ deps: readonly unknown[]; result: Async<T> } | null>(null);
  useEffect(
    () =>
      loadWhileLive(
        load,
        (value) => { setSettled({ deps, result: { state: "ok", value } }); },
        (error) => { setSettled({ deps, result: { state: "error", error } }); },
      ),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    deps,
  );
  return settled && sameDeps(settled.deps, deps) ? settled.result : { state: "loading" };
}
