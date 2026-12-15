import { useCallback, useEffect, useRef } from "react";
import { STORAGE_SAVE_DEBOUNCE_MS } from "../constants";
import { desktop, reportDesktopError, subscribe } from "../desktop";

const flushCallbacks = new Set<() => Promise<void>>();

if (desktop) {
  const api = desktop;
  subscribe<number>("clipdev:flush", (id) => {
    void Promise.allSettled([...flushCallbacks].map((flush) => flush())).then(async (results) => {
      const saved = results.every((result) => result.status === "fulfilled");
      await api.finishExit(id, saved);
      if (!saved) {
        window.alert(document.documentElement.lang === "en"
          ? "ClipDev could not save your changes."
          : "ClipDev no pudo guardar tus cambios.");
      }
    }).catch(reportDesktopError);
  });
}

export function usePersistedItems<T>(
  items: T[],
  key: string,
  saveToDisk?: (items: T[]) => Promise<void>,
) {
  const latest = useRef(items);
  const persisted = useRef<T[] | undefined>(undefined);
  const pending = useRef(Promise.resolve());
  latest.current = items;

  const flush = useCallback(() => {
    const save = pending.current.catch(() => {}).then(async () => {
      const snapshot = latest.current;
      if (persisted.current === snapshot) return;
      if (saveToDisk) {
        await saveToDisk(snapshot);
      } else {
        localStorage.setItem(key, JSON.stringify(snapshot));
      }
      persisted.current = snapshot;
    });
    pending.current = save;
    return save;
  }, [key, saveToDisk]);

  useEffect(() => {
    const onUnload = () => {
      if (!saveToDisk) {
        try {
          localStorage.setItem(key, JSON.stringify(latest.current));
        } catch (error) {
          reportDesktopError(error);
        }
      }
    };
    flushCallbacks.add(flush);
    window.addEventListener("beforeunload", onUnload);
    return () => {
      flushCallbacks.delete(flush);
      window.removeEventListener("beforeunload", onUnload);
    };
  }, [flush, key, saveToDisk]);

  useEffect(() => {
    const timer = setTimeout(() => void flush().catch(reportDesktopError), STORAGE_SAVE_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [flush, items]);
}
