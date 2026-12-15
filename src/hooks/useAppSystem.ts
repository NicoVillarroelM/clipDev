import { useState, useEffect, useCallback } from "react";
import { desktop, openExternal, reportDesktopError, type UpdateStatus } from "../desktop";
import { APP_VERSION } from "../constants";

export function useAppSystem() {
  const [appVersion, setAppVersion] = useState(APP_VERSION);
  const [autoLaunch, setAutoLaunch] = useState({ enabled: false, supported: false });
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus>({ status: "idle" });

  useEffect(() => {
    if (!desktop) return;
    const api = desktop;
    let active = true;
    const updates = api.onUpdateStatus(setUpdateStatus);
    const launch = api.onAutoLaunch(setAutoLaunch);
    void api.getVersion().then((version) => {
      if (active) setAppVersion(version);
    }).catch(reportDesktopError);
    void updates.ready.then(api.getUpdateStatus).then((status) => {
      if (active) setUpdateStatus(status);
    }).catch(reportDesktopError);
    void launch.ready.then(api.getAutoLaunch).then((state) => {
      if (active) setAutoLaunch(state);
    }).catch(reportDesktopError);

    return () => {
      active = false;
      updates.dispose();
      launch.dispose();
    };
  }, []);

  const handleToggleAutoLaunch = useCallback(async () => {
    if (!desktop || !autoLaunch.supported) return;
    try {
      setAutoLaunch(await desktop.setAutoLaunch(!autoLaunch.enabled));
    } catch (error) {
      reportDesktopError(error);
    }
  }, [autoLaunch]);

  const handleCheckForUpdates = useCallback(async () => {
    if (!desktop) return;
    setUpdateStatus({ status: "checking" });
    try {
      setUpdateStatus(await desktop.checkForUpdates());
    } catch (error) {
      setUpdateStatus({ status: "error", message: String(error) });
    }
  }, []);

  return {
    appVersion,
    autoLaunch: autoLaunch.enabled,
    autoLaunchSupported: autoLaunch.supported,
    updateStatus,
    handleToggleAutoLaunch,
    handleCheckForUpdates,
    handleRestartAndInstall: () => void desktop?.installUpdate().catch(reportDesktopError),
    handleOpenExternal: openExternal,
  };
}
