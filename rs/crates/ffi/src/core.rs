//! What each phone call does, the same on Android and iOS: bytes in, bytes out (`wire`). The JNI functions (`lib.rs`)
//! and the C functions (`c_api`) only move the bytes across.

use crate::phone::{self, Phone};
use crate::wire::Out;
use crate::{backup, place, screens, trackers, updates};
use std::path::Path;
use std::sync::Mutex;

/// The phone's state files, once `open` has run.
static PHONE: Mutex<Option<Phone>> = Mutex::new(None);

/// The calls, by the number the C side passes (`Core.swift` keeps the same numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Op {
    /// The app's own files folder, as UTF-8: opens the states there and gives them.
    Open = 1,
    /// A downloaded state file's path, as UTF-8: takes it in and gives the states.
    ImportState = 2,
    Search = 3,
    Places = 4,
    StateAt = 5,
    Product = 6,
    Deals = 7,
    Reports = 8,
    Profile = 9,
    Trip = 10,
    Update = 11,
    Trackers = 12,
    Backup = 13,
    BackupProgress = 14,
    UpdateProgress = 15,
    Layers = 16,
    States = 17,
    Shape = 18,
    Circle = 19,
    /// A store id: its page (`Phone::store_page`).
    Store = 20,
    /// Typed text: suggestions for the "What?" box (`search::suggest`).
    Suggest = 21,
    /// A spot (latitude, longitude): the state on the phone that holds it starts being read in, so the search that
    /// follows doesn't wait on storage. No network. The answer: its code, or "" when no state on the phone holds it.
    Warm = 22,
    /// One byte: 0 when the app has left the screen (every state file's pages are let go), 1 when it's back (the last
    /// search's state is read in again). `Phone::rest`.
    Rest = 23,
    /// `Open` for a background job: the state files are opened but none is read in.
    OpenQuiet = 24,
}

impl Op {
    pub fn from_code(code: u32) -> Option<Op> {
        use Op::*;
        [
            Open, ImportState, Search, Places, StateAt, Product, Deals, Reports, Profile, Trip, Update, Trackers, Backup,
            BackupProgress, UpdateProgress, Layers, States, Shape, Circle, Store, Suggest, Warm, Rest, OpenQuiet,
        ]
        .into_iter()
        .find(|o| *o as u32 == code)
    }
}

/// Runs `f`, turning an error or a panic into an error answer.
fn answer(f: impl FnOnce() -> Result<Vec<u8>, String>) -> Vec<u8> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(message)) => Out::error(&message),
        Err(p) => Out::error(p.downcast_ref::<&str>().copied().or(p.downcast_ref::<String>().map(String::as_str)).unwrap_or("Rust panicked")),
    }
}

/// Runs `f` holding the lock. Nothing that waits on the network runs under it: the screens call Rust on their own
/// thread, and would freeze until the routing server answered.
fn with_phone<T>(f: impl FnOnce(&mut Phone) -> Result<T, String>) -> Result<T, String> {
    let mut p = PHONE.lock().unwrap_or_else(|e| e.into_inner());
    f(p.as_mut().ok_or("open hasn't run")?)
}

fn text(input: &[u8]) -> Result<String, String> {
    String::from_utf8(input.to_vec()).map_err(|e| e.to_string())
}

/// `call`, when reading the input across the boundary may already have failed.
pub fn call_with(op: Op, input: Result<Vec<u8>, String>) -> Vec<u8> {
    match input {
        Ok(input) => call(op, &input),
        Err(message) => Out::error(&message),
    }
}

/// One call: its answer, or an error answer.
pub fn call(op: Op, input: &[u8]) -> Vec<u8> {
    match op {
        Op::BackupProgress => {
            let mut o = Out::ok();
            o.text(&backup::progress_text());
            return o.finish();
        }
        Op::UpdateProgress => {
            let mut o = Out::ok();
            o.text(&updates::progress_text());
            return o.finish();
        }
        _ => {}
    }
    answer(|| match op {
        Op::Open | Op::OpenQuiet => {
            let phone = Phone::open_for(Path::new(&text(input)?), op == Op::Open)?;
            let states = phone.states();
            *PHONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(phone);
            Ok(states)
        }
        Op::ImportState => {
            let path = text(input)?;
            with_phone(|p| {
                p.import(Path::new(&path))?;
                Ok(p.states())
            })
        }
        Op::Search => {
            let search = with_phone(|p| p.prepare(input, None))?;
            let found = search.run()?;
            with_phone(|p| Ok(p.searched(found)))
        }
        Op::Places => place::places(input),
        // A spot inside a state on the phone needs no lookup; only a spot outside them all asks the network.
        Op::StateAt => match with_phone(|p| p.state_holding(input)).ok().flatten() {
            Some(st) => {
                let mut o = Out::ok();
                o.text(st.usps());
                Ok(o.finish())
            }
            None => place::state_at(input),
        },
        Op::Warm => {
            let st = with_phone(|p| p.state_holding(input))?;
            let mut o = Out::ok();
            o.text(st.map_or("", model::State::usps));
            Ok(o.finish())
        }
        Op::Rest => with_phone(|p| {
            p.rest(input.first() != Some(&1));
            Ok(Out::ok().finish())
        }),
        Op::Product => with_phone(|p| p.product(input)),
        Op::Store => with_phone(|p| p.store_page(input)),
        Op::Suggest => with_phone(|p| p.suggest(input)),
        Op::Deals => with_phone(|p| p.deals(input)),
        Op::Reports => with_phone(|p| p.reports(input)),
        // Checking the alerts and the digest run the saved searches, which may ask the routing server.
        Op::Profile => match input.first() {
            Some(12) => {
                let results = screens::ran(with_phone(|p| Ok(p.saved_runs(false)))?);
                with_phone(|p| p.alerts_checked(&results))
            }
            Some(19) => {
                let weekly = input.get(1) == Some(&1);
                let results = screens::ran(with_phone(|p| Ok(p.saved_runs(true)))?);
                with_phone(|p| Ok(p.digest(weekly, &results)))
            }
            _ => with_phone(|p| p.profile_op(input)),
        },
        // The route through the cart's stores: asks the routing server, not holding the lock while it waits.
        Op::Trip => {
            let ask = with_phone(|p| p.trip_ask(input))?;
            let routed = ask.route()?;
            with_phone(|p| p.trip_answer(&ask, &routed))
        }
        // Brings the state files up to date, or adds states; then the saved searches' alerts and the price trackers.
        Op::Update => {
            let ask = with_phone(|p| p.update_ask(input))?;
            let fetched = ask.fetch();
            let done = with_phone(|p| p.update_done(fetched))?;
            let alerts = if done.changed() {
                let results = screens::ran(with_phone(|p| Ok(p.saved_runs(false)))?);
                let n = with_phone(|p| p.alerts_checked_count(&results))?;
                // The price trackers count today's numbers from the new files.
                let measured = trackers::measure(with_phone(|p| Ok(p.tracker_runs(&[])))?);
                with_phone(|p| p.tracked(measured))?;
                n
            } else {
                0
            };
            with_phone(|p| Ok(p.update_answer(&done, alerts)))
        }
        // Making a tracker, counting them again and listing a tracker's items run its searches, without the lock.
        Op::Trackers => match input.first() {
            Some(2 | 6 | 8) => {
                let ids = match input[0] {
                    2 => vec![with_phone(|p| p.tracker_new(input))?],
                    8 => vec![with_phone(|p| p.tracker_add_store(input))?],
                    _ => vec![],
                };
                let measured = trackers::measure(with_phone(|p| Ok(p.tracker_runs(&ids)))?);
                with_phone(|p| {
                    p.tracked(measured)?;
                    Ok(p.trackers_answer())
                })
            }
            Some(7) => {
                let (ask, baseline) = with_phone(|p| p.tracker_items_ask(input))?;
                Ok(trackers::tracker_items(ask, baseline))
            }
            _ => with_phone(|p| p.trackers_op(input)),
        },
        // One slice of the phone's own refresh from the sources, with no lock held while it runs.
        Op::Backup => {
            let ask = with_phone(|p| p.backup_ask(input))?;
            let steps = ask.run();
            let (answer, changed) = with_phone(|p| p.backup_done(steps))?;
            if changed {
                let results = screens::ran(with_phone(|p| Ok(p.saved_runs(false)))?);
                with_phone(|p| p.alerts_checked_count(&results))?;
                let measured = trackers::measure(with_phone(|p| Ok(p.tracker_runs(&[])))?);
                with_phone(|p| p.tracked(measured))?;
            }
            Ok(answer)
        }
        Op::Layers => with_phone(|p| p.layers()),
        Op::States => with_phone(|p| Ok(p.states())),
        Op::Shape => phone::shape(input),
        Op::Circle => phone::circle(input),
        Op::BackupProgress | Op::UpdateProgress => unreachable!(),
    })
}
