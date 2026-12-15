import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ClipItem, NoteItem } from "./types/clip";

export type UpdateStatus =
  | { status: "idle" | "checking" }
  | { status: "available" | "downloaded"; version: string }
  | { status: "downloading"; version: string; percent: number }
  | { status: "not-available"; currentVersion: string }
  | { status: "manual-download"; version: string; downloadUrl: string }
  | { status: "error"; message: string };

export interface StorageSnapshot {
  clips: ClipItem[];
  notes: NoteItem[] | null;
}

type ClipboardEntry =
  | { type: "text"; content: string }
  | { type: "image"; content: string; width: number; height: number; sizeLabel: string };

type AutoLaunch = { enabled: boolean; supported: boolean };
type ClipboardPayload = { text: string; html?: string };

export function reportDesktopError(error: unknown) {
  console.error("ClipDev", error);
}

export function subscribe<T>(event: string, onEvent: (value: T) => void) {
  let active = true;
  const subscription = listen<T>(event, ({ payload }) => {
    if (active) onEvent(payload);
  });
  void subscription.catch(reportDesktopError);
  return {
    ready: subscription,
    dispose: () => {
      active = false;
      void subscription.then((unlisten) => unlisten(), reportDesktopError);
    },
  };
}

export const desktop = isTauri() ? {
  loadStorage: () => invoke<StorageSnapshot>("load_storage"),
  saveClips: (clips: ClipItem[]) => invoke<void>("save_clips", { clips }),
  saveNotes: (notes: NoteItem[]) => invoke<void>("save_notes", { notes }),
  currentClipboard: () => invoke<ClipboardEntry | null>("clipboard_current"),
  onClipboard: (handler: (entry: ClipboardEntry) => void) => subscribe("clipdev:clipboard", handler),
  writeText: (payload: ClipboardPayload) => invoke<void>("clipboard_write_text", { payload }),
  writeImage: (dataUrl: string) => invoke<void>("clipboard_write_image", { dataUrl }),
  minimize: () => invoke<void>("minimize_window"),
  hide: () => invoke<void>("hide_window"),
  drag: () => getCurrentWindow().startDragging(),
  setZoom: (factor: number) => invoke<void>("set_zoom", { factor }),
  setGlass: (enabled: boolean) => invoke<void>("set_glass", { enabled }),
  getVersion: () => invoke<string>("app_version"),
  getAutoLaunch: () => invoke<AutoLaunch>("get_auto_launch"),
  setAutoLaunch: (enabled: boolean) => invoke<AutoLaunch>("set_auto_launch", { enabled }),
  onAutoLaunch: (handler: (state: AutoLaunch) => void) => subscribe("clipdev:autostart", handler),
  getUpdateStatus: () => invoke<UpdateStatus>("update_status"),
  checkForUpdates: () => invoke<UpdateStatus>("check_updates"),
  onUpdateStatus: (handler: (state: UpdateStatus) => void) => subscribe("clipdev:update", handler),
  installUpdate: () => invoke<void>("install_update"),
  finishExit: (id: number, saved: boolean) => invoke<void>("finish_exit", { id, saved }),
  openExternal: (url: string) => invoke<void>("open_external", { url }),
} : undefined;

export function openExternal(url: string) {
  if (desktop) {
    void desktop.openExternal(url).catch(reportDesktopError);
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}
