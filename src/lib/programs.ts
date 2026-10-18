// Each state's cannabis program as of mid-2025, for the Reports screen. Laws change; check the
// state's own site before relying on this. "adult-use" means anyone 21+ can buy (some states
// have no licensed stores yet), "medical" a medical-card program with dispensaries, "low-THC"
// only low-THC or CBD products for some patients, "none" no program.

export type Program = "adult-use" | "medical" | "low-THC" | "none";

export const PROGRAMS_AS_OF = "mid-2025";

export const PROGRAMS: Record<string, { program: Program; note?: string }> = {
  AK: { program: "adult-use" }, AZ: { program: "adult-use" }, CA: { program: "adult-use" }, CO: { program: "adult-use" },
  CT: { program: "adult-use" }, DE: { program: "adult-use", note: "adult-use sales began in 2025" },
  IL: { program: "adult-use" }, ME: { program: "adult-use" }, MD: { program: "adult-use" }, MA: { program: "adult-use" },
  MI: { program: "adult-use" }, MN: { program: "adult-use", note: "adult-use stores opening from 2025" },
  MO: { program: "adult-use" }, MT: { program: "adult-use" }, NV: { program: "adult-use" }, NJ: { program: "adult-use" },
  NM: { program: "adult-use" }, NY: { program: "adult-use" }, OH: { program: "adult-use" }, OR: { program: "adult-use" },
  RI: { program: "adult-use" }, VT: { program: "adult-use" }, WA: { program: "adult-use" },
  VA: { program: "adult-use", note: "possession is legal; no licensed adult-use stores yet" },
  DC: { program: "adult-use", note: "possession is legal; no licensed adult-use sales" },
  AL: { program: "medical", note: "program licensing still in progress" }, AR: { program: "medical" },
  FL: { program: "medical" }, HI: { program: "medical" }, KY: { program: "medical", note: "program began in 2025" },
  LA: { program: "medical" }, MS: { program: "medical" }, NH: { program: "medical" }, ND: { program: "medical" },
  OK: { program: "medical" }, PA: { program: "medical" }, SD: { program: "medical" }, UT: { program: "medical" },
  WV: { program: "medical" }, NE: { program: "medical", note: "voters approved medical cannabis in 2024; rules still being set up" },
  GA: { program: "low-THC" }, TX: { program: "low-THC" }, IA: { program: "low-THC" }, IN: { program: "low-THC" },
  NC: { program: "low-THC" }, SC: { program: "low-THC" }, TN: { program: "low-THC" }, WI: { program: "low-THC" },
  WY: { program: "low-THC" },
  ID: { program: "none" }, KS: { program: "none" },
};
