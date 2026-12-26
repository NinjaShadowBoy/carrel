// Keeps his canvas as fine as the screen shows it, however far the page is
// zoomed in: by the browser (a new devicePixelRatio) or by pinching.

/** The largest canvas side; past it the memory costs more than eyes can see. */
export const FINEST = 4096

/** Canvas pixels per side for a drawing this many CSS pixels wide. */
export function fineness(width: number, ratio = devicePixelRatio || 1, pinch = visualViewport?.scale ?? 1) {
  // Pinching moves by hairs: go up in half steps instead of at every one.
  return Math.min(FINEST, Math.round(width * ratio * Math.max(1, Math.ceil(pinch * 2 - .02) / 2)))
}

/** Calls `changed` whenever the zoom may have; returns how to stop. */
export function onZoom(changed: () => void) {
  // A zoomed page can keep every CSS size, which no ResizeObserver notices.
  const stop = new AbortController(), { signal } = stop
  window.addEventListener('resize', changed, { signal })
  window.visualViewport?.addEventListener('resize', changed, { signal })
  // A window moved to a finer screen is not resized: ask about the ratio itself.
  const watchRatio = () => window.matchMedia?.(`(resolution: ${devicePixelRatio}dppx)`)
    .addEventListener('change', () => { changed(); watchRatio() }, { once: true, signal })
  watchRatio()
  return () => stop.abort()
}
