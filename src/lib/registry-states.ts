// The states whose license lists potHole reads (src/ingest/registry.ts), kept here so the screens can list them without
// pulling in the readers.
export const REGISTRY_STATES = ["MO", "MI", "OK", "NY", "CT", "MA", "WA", "CA"] as const;
export type RegistryState = (typeof REGISTRY_STATES)[number];
