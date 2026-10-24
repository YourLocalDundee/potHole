//! The 50 states and DC as one-byte codes, in the order of `STATES` in `src/lib/states.ts`. A state's code is its
//! place in that list plus one, so 0 stays free for "no state".

const STATES: [(&str, &str); 51] = [
    ("AL", "Alabama"), ("AK", "Alaska"), ("AZ", "Arizona"), ("AR", "Arkansas"), ("CA", "California"),
    ("CO", "Colorado"), ("CT", "Connecticut"), ("DE", "Delaware"), ("DC", "District of Columbia"), ("FL", "Florida"),
    ("GA", "Georgia"), ("HI", "Hawaii"), ("ID", "Idaho"), ("IL", "Illinois"), ("IN", "Indiana"), ("IA", "Iowa"),
    ("KS", "Kansas"), ("KY", "Kentucky"), ("LA", "Louisiana"), ("ME", "Maine"), ("MD", "Maryland"),
    ("MA", "Massachusetts"), ("MI", "Michigan"), ("MN", "Minnesota"), ("MS", "Mississippi"), ("MO", "Missouri"),
    ("MT", "Montana"), ("NE", "Nebraska"), ("NV", "Nevada"), ("NH", "New Hampshire"), ("NJ", "New Jersey"),
    ("NM", "New Mexico"), ("NY", "New York"), ("NC", "North Carolina"), ("ND", "North Dakota"), ("OH", "Ohio"),
    ("OK", "Oklahoma"), ("OR", "Oregon"), ("PA", "Pennsylvania"), ("RI", "Rhode Island"), ("SC", "South Carolina"),
    ("SD", "South Dakota"), ("TN", "Tennessee"), ("TX", "Texas"), ("UT", "Utah"), ("VT", "Vermont"),
    ("VA", "Virginia"), ("WA", "Washington"), ("WV", "West Virginia"), ("WI", "Wisconsin"), ("WY", "Wyoming"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
#[rkyv(derive(Debug, PartialEq, Eq))]
pub struct State(u8);

impl State {
    pub fn all() -> impl Iterator<Item = State> {
        (1..=STATES.len() as u8).map(State)
    }

    pub const fn code(self) -> u8 {
        self.0
    }

    pub fn from_code(code: u8) -> Option<State> {
        (1..=STATES.len() as u8).contains(&code).then_some(State(code))
    }

    /// "OK"
    pub fn usps(self) -> &'static str {
        STATES[self.0 as usize - 1].0
    }

    /// "Oklahoma"
    pub fn name(self) -> &'static str {
        STATES[self.0 as usize - 1].1
    }

    /// "Oklahoma", "OK" or "ok" (`toStateCode`). None when it isn't a US state.
    pub fn parse(value: &str) -> Option<State> {
        let v = value.trim();
        STATES
            .iter()
            .position(|(code, name)| code.eq_ignore_ascii_case(v) || name.eq_ignore_ascii_case(v))
            .map(|i| State(i as u8 + 1))
    }
}

impl std::fmt::Display for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.usps())
    }
}
