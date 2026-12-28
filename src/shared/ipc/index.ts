export { invoke, Channel } from "@tauri-apps/api/core";
export { listen } from "@tauri-apps/api/event";

// Handle async listener registration completing after React cleanup.
export function listenerScope(onError: (error: unknown) => void) {
  const disposers = new Set<() => void>();
  let active = true;
  return {
    async add(subscription: Promise<() => void>) {
      try {
        const stop = await subscription;
        if (active) disposers.add(stop);
        else stop();
      } catch (cause) {
        if (active) onError(cause);
      }
    },
    close() {
      active = false;
      for (const stop of disposers) stop();
      disposers.clear();
    },
  };
}
