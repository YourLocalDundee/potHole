//! Each state's cannabis program as of mid-2025, for the Reports screen (`src/lib/programs.ts`). Laws change; check the
//! state's own site before relying on this. "adult-use" means anyone 21+ can buy (some states have no licensed stores
//! yet), "medical" a medical-card program with dispensaries, "low-THC" only low-THC or CBD products for some patients,
//! "none" no program.

pub const PROGRAMS_AS_OF: &str = "mid-2025";

/// (state, program, note). A state not listed has no program.
pub const PROGRAMS: [(&str, &str, Option<&str>); 51] = [
    ("AK", "adult-use", None),
    ("AZ", "adult-use", None),
    ("CA", "adult-use", None),
    ("CO", "adult-use", None),
    ("CT", "adult-use", None),
    ("DE", "adult-use", Some("adult-use sales began in 2025")),
    ("IL", "adult-use", None),
    ("ME", "adult-use", None),
    ("MD", "adult-use", None),
    ("MA", "adult-use", None),
    ("MI", "adult-use", None),
    ("MN", "adult-use", Some("adult-use stores opening from 2025")),
    ("MO", "adult-use", None),
    ("MT", "adult-use", None),
    ("NV", "adult-use", None),
    ("NJ", "adult-use", None),
    ("NM", "adult-use", None),
    ("NY", "adult-use", None),
    ("OH", "adult-use", None),
    ("OR", "adult-use", None),
    ("RI", "adult-use", None),
    ("VT", "adult-use", None),
    ("WA", "adult-use", None),
    ("VA", "adult-use", Some("possession is legal; no licensed adult-use stores yet")),
    ("DC", "adult-use", Some("possession is legal; no licensed adult-use sales")),
    ("AL", "medical", Some("program licensing still in progress")),
    ("AR", "medical", None),
    ("FL", "medical", None),
    ("HI", "medical", None),
    ("KY", "medical", Some("program began in 2025")),
    ("LA", "medical", None),
    ("MS", "medical", None),
    ("NH", "medical", None),
    ("ND", "medical", None),
    ("OK", "medical", None),
    ("PA", "medical", None),
    ("SD", "medical", None),
    ("UT", "medical", None),
    ("WV", "medical", None),
    ("NE", "medical", Some("voters approved medical cannabis in 2024; rules still being set up")),
    ("GA", "low-THC", None),
    ("TX", "low-THC", None),
    ("IA", "low-THC", None),
    ("IN", "low-THC", None),
    ("NC", "low-THC", None),
    ("SC", "low-THC", None),
    ("TN", "low-THC", None),
    ("WI", "low-THC", None),
    ("WY", "low-THC", None),
    ("ID", "none", None),
    ("KS", "none", None),
];

/// A state's program and its note (`PROGRAMS[code] ?? { program: "none" }`).
pub fn program_of(state: &str) -> (&'static str, Option<&'static str>) {
    PROGRAMS.iter().find(|(s, _, _)| *s == state).map_or(("none", None), |(_, p, n)| (*p, *n))
}
