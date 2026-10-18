// Settings kept in the app_settings table, shared by every screen and the scheduler.
import { pool } from "@/lib/db";

export interface AppSettings {
  /** Run the scheduled menu refresh while the app is running. */
  scheduleEnabled: boolean;
  /** Spread each scheduled refresh's stores over this many minutes. */
  spreadMinutes: number;
  /**
   * Joseph's states, refreshed every 12 hours (or 24 when a pass takes longer); areas elsewhere refresh weekly while
   * used, else every two weeks. The refresh_schedule view (db/schema.sql) reads this, with the same default.
   */
  coreStates: string[];
}

export const DEFAULT_SETTINGS: AppSettings = {
  scheduleEnabled: true,
  spreadMinutes: 30,
  coreStates: ["OK", "MO", "MI"],
};

export async function getSettings(): Promise<AppSettings> {
  const { rows } = await pool.query<{ key: string; value: unknown }>(`SELECT key, value FROM app_settings`);
  const out = { ...DEFAULT_SETTINGS } as Record<string, unknown>;
  for (const r of rows) if (r.key in DEFAULT_SETTINGS) out[r.key] = r.value;
  return out as unknown as AppSettings;
}

export async function setSettings(patch: Partial<AppSettings>) {
  for (const [k, v] of Object.entries(patch)) {
    if (!(k in DEFAULT_SETTINGS)) continue;
    await pool.query(
      `INSERT INTO app_settings (key, value) VALUES ($1, $2::jsonb)
       ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value`,
      [k, JSON.stringify(v)],
    );
  }
}
