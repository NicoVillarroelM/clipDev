import { useState, useCallback } from "react";
import type { NoteItem } from "../types/clip";
import { STORAGE_KEYS } from "../constants";

import { desktop } from "../desktop";
import { usePersistedItems } from "./usePersistedItems";

interface UseNotesOptions {
  initialTitle: string;
  initialContent: string;
  initialNotes?: NoteItem[] | null;
}

export function useNotes({ initialTitle, initialContent, initialNotes }: UseNotesOptions) {
  const [notes, setNotes] = useState<NoteItem[]>(() => {
    if (initialNotes) return initialNotes;
    if (initialNotes === undefined) {
      try {
        const saved = localStorage.getItem(STORAGE_KEYS.NOTES);
        if (saved) return JSON.parse(saved);
      } catch {}
    }
    return [{
      id: "welcome-note",
      title: initialTitle,
      content: initialContent,
      color: "amber",
      updatedAt: Date.now(),
    }];
  });
  usePersistedItems(notes, STORAGE_KEYS.NOTES, desktop?.saveNotes);

  const handleSaveNote = useCallback((updatedNote: NoteItem) => {
    setNotes((prev) => {
      const exists = prev.some((n) => n.id === updatedNote.id);
      if (exists) {
        return prev.map((n) => (n.id === updatedNote.id ? updatedNote : n));
      }
      return [updatedNote, ...prev];
    });
  }, []);

  const handleDeleteNote = useCallback((id: string) => {
    setNotes((prev) => prev.filter((n) => n.id !== id));
  }, []);

  return {
    notes,
    setNotes,
    handleSaveNote,
    handleDeleteNote,
  };
}
