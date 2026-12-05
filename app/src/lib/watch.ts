// Cheap-upgrade alerts and the vendor search (Alt+R): small shared stores, so the main window
// and the floating panel show the same thing.
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Upgrade } from "./types";

export interface Alert {
  upgrade: Upgrade;
  foundAt: number;
}

export interface AlertsState {
  alerts: Alert[];
  status: string;
  running: boolean;
  lastRound: number | null;
}

export interface AlertOptions {
  enabled: boolean;
  slots: string[];
  maxPriceEx: number;
  minGain: number;
  everyMinutes: number;
}

export interface VendorWant {
  label: string;
  piece: string;
  stat: string;
}

export interface VendorSearch {
  text: string;
  wants: VendorWant[];
  leftOut: string[];
  lang: string;
  build: string;
}

export type VendorEvent = { kind: "copied"; search: VendorSearch; at: number } | { kind: "error"; message: string; at: number };

function store<T>(initial: T) {
  let value = initial;
  const subs = new Set<(v: T) => void>();
  return {
    get: () => value,
    set(v: T) {
      value = v;
      subs.forEach((f) => f(v));
    },
    use(start: () => void): T {
      const [v, setV] = useState(value);
      useEffect(() => {
        start();
        subs.add(setV);
        setV(value);
        return () => {
          subs.delete(setV);
        };
      }, []);
      return v;
    },
  };
}

const alerts = store<AlertsState>({ alerts: [], status: "", running: false, lastRound: null });
const vendor = store<VendorEvent | null>(null);

let listening = false;
function ensure() {
  if (listening) return;
  listening = true;
  invoke<AlertsState>("alerts_state").then(alerts.set).catch(() => {});
  listen<AlertsState>("alerts", ({ payload }) => alerts.set(payload)).catch(() => {
    listening = false;
  });
  listen<{ kind: "copied"; search: VendorSearch } | { kind: "error"; message: string }>("vendor", ({ payload }) =>
    vendor.set({ ...payload, at: Date.now() } as VendorEvent),
  ).catch(() => {});
}

export const useAlerts = () => alerts.use(ensure);
export const useVendorEvent = () => vendor.use(ensure);

export function dismissAlert(listingId: string) {
  invoke("dismiss_alert", { listingId }).catch(() => {});
}
