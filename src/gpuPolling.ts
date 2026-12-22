/** A screen-owned poller: no overlapping requests, hidden-window work, or late updates. */
export function startGpuPolling<T>(
  query: () => Promise<T>,
  onValue: (value: T | null) => void,
  visibility: Pick<
    Document,
    "hidden" | "addEventListener" | "removeEventListener"
  > = document,
  intervalMs = 2000,
): () => void {
  let stopped = false;
  let pending = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function poll() {
    if (stopped || visibility.hidden || pending) return;
    pending = true;
    try {
      const value = await query();
      if (!stopped && !visibility.hidden) onValue(value);
    } catch {
      if (!stopped && !visibility.hidden) onValue(null);
    } finally {
      pending = false;
      if (!stopped && !visibility.hidden) timer = setTimeout(poll, intervalMs);
    }
  }

  function onVisibility() {
    clearTimeout(timer);
    if (!visibility.hidden) void poll();
  }

  visibility.addEventListener("visibilitychange", onVisibility);
  void poll();
  return () => {
    stopped = true;
    clearTimeout(timer);
    visibility.removeEventListener("visibilitychange", onVisibility);
  };
}
