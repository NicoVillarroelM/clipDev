import { useState, useEffect, useMemo, useCallback } from "react";
import type { ClipItem, FilterType } from "../types/clip";
import { detectContentType } from "../utils/detector";
import { STORAGE_KEYS } from "../constants";

import { desktop, reportDesktopError } from "../desktop";
import { usePersistedItems } from "./usePersistedItems";

interface UseClipsOptions {
  imageFilterLabel: string;
  initialClips?: ClipItem[];
}

export function useClips({ imageFilterLabel, initialClips }: UseClipsOptions) {
  const [searchQuery, setSearchQuery] = useState("");
  const [activeFilter, setActiveFilter] = useState<FilterType>("all");

  const [clips, setClips] = useState<ClipItem[]>(() => {
    if (initialClips) return initialClips;
    try {
      const saved = localStorage.getItem(STORAGE_KEYS.CLIPS);
      return saved ? JSON.parse(saved) : [];
    } catch {
      return [];
    }
  });

  usePersistedItems(clips, STORAGE_KEYS.CLIPS, desktop?.saveClips);

  useEffect(() => {
    if (!desktop) return;
    const api = desktop;

    const addClip = (newText: string) => {
      const trimmed = newText.trim();
      if (!trimmed) return;

      setClips((prev) => {
        const existingIndex = prev.findIndex((c) => c.content === trimmed);
        const type = detectContentType(trimmed);

        if (existingIndex !== -1) {
          const item = prev[existingIndex];
          const updated = { ...item, createdAt: Date.now() };
          const rest = prev.filter((_, i) => i !== existingIndex);
          return [updated, ...rest];
        }

        const newClip: ClipItem = {
          id: crypto.randomUUID(),
          content: trimmed,
          type,
          pinned: false,
          createdAt: Date.now(),
        };

        return [newClip, ...prev];
      });
    };

    const addImageClip = (data: { content: string; width: number; height: number; sizeLabel: string }) => {
      setClips((prev) => {
        const existingIndex = prev.findIndex((c) => c.type === "image" && c.content === data.content);

        if (existingIndex !== -1) {
          const item = prev[existingIndex];
          const updated = { ...item, createdAt: Date.now() };
          const rest = prev.filter((_, i) => i !== existingIndex);
          return [updated, ...rest];
        }

        const newClip: ClipItem = {
          id: crypto.randomUUID(),
          content: data.content,
          type: "image",
          imageWidth: data.width,
          imageHeight: data.height,
          imageSize: data.sizeLabel,
          pinned: false,
          createdAt: Date.now(),
        };

        return [newClip, ...prev];
      });
    };

    let active = true;
    let received = false;
    const addEntry: Parameters<typeof api.onClipboard>[0] = (entry) => {
      if (entry.type === "text") addClip(entry.content);
      else addImageClip(entry);
    };
    const listener = api.onClipboard((entry) => {
      received = true;
      addEntry(entry);
    });
    void listener.ready.then(() => api.currentClipboard()).then((entry) => {
      if (active && !received && entry) addEntry(entry);
    }).catch(reportDesktopError);

    return () => {
      active = false;
      listener.dispose();
    };
  }, []);

  const handleCopy = useCallback((content: string | { text: string; html?: string }) => {
    const payload = typeof content === "string" ? { text: content } : content;
    if (desktop) {
      const write = typeof content === "string" && content.startsWith("data:image/")
        ? desktop.writeImage(content)
        : desktop.writeText(payload);
      void write.catch(reportDesktopError);
      return;
    }
    const { text, html } = payload;
    if (typeof ClipboardItem !== "undefined" && html) {
      void navigator.clipboard.write([new ClipboardItem({
        "text/plain": new Blob([text], { type: "text/plain" }),
        "text/html": new Blob([html], { type: "text/html" }),
      })]).catch(() => navigator.clipboard.writeText(text)).catch(reportDesktopError);
    } else {
      void navigator.clipboard.writeText(text).catch(reportDesktopError);
    }
  }, []);

  const handleTogglePin = useCallback((id: string) => {
    setClips((prev) =>
      prev.map((c) => (c.id === id ? { ...c, pinned: !c.pinned } : c))
    );
  }, []);

  const handleDeleteClip = useCallback((id: string) => {
    setClips((prev) => prev.filter((c) => c.id !== id));
  }, []);

  const handleConfirmClearUnpinned = useCallback(() => {
    setClips((prev) => prev.filter((c) => c.pinned));
  }, []);

  const filteredClips = useMemo(() => {
    return clips.filter((clip) => {
      if (activeFilter === "pinned" && !clip.pinned) return false;
      if (activeFilter === "code" && clip.type !== "code") return false;
      if (activeFilter === "url" && clip.type !== "url") return false;
      if (activeFilter === "color" && clip.type !== "color") return false;
      if (activeFilter === "image" && clip.type !== "image") return false;

      if (searchQuery.trim() !== "") {
        if (clip.type === "image") {
          return imageFilterLabel.toLowerCase().includes(searchQuery.toLowerCase().trim());
        }
        return clip.content
          .toLowerCase()
          .includes(searchQuery.toLowerCase().trim());
      }

      return true;
    });
  }, [clips, activeFilter, searchQuery, imageFilterLabel]);

  const unpinnedCount = useMemo(() => clips.filter((c) => !c.pinned).length, [clips]);

  return {
    clips,
    setClips,
    searchQuery,
    setSearchQuery,
    activeFilter,
    setActiveFilter,
    filteredClips,
    unpinnedCount,
    handleCopy,
    handleTogglePin,
    handleDeleteClip,
    handleConfirmClearUnpinned,
  };
}
