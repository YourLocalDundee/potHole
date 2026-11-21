//! Answers from the network kept on the phone, so asking the same thing again needs no request and works with no
//! signal: places found (Photon, zippopotam.us), drive minutes and drive-time areas (the routing server). Each kind is
//! one small text file in the app's files folder, a line per answer: the day it was got, the question, the answer.
//! An answer is used for `days` days; past `cap` answers the oldest go.
//!
//! Nothing here changes an answer: what's kept is what the server said for the same question.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// The app's files folder (`Phone::open`); until it's set, answers are kept in memory only.
pub fn set_dir(files_dir: &Path) {
    let _ = DIR.set(files_dir.to_owned());
}

fn today() -> i64 {
    crate::screens::now_ms() / 86_400_000
}

pub struct Kept {
    file: &'static str,
    cap: usize,
    days: i64,
    /// Question to (day got, answer); None until first used, when the file is read.
    map: Mutex<Option<HashMap<String, (i64, String)>>>,
}

impl Kept {
    pub const fn new(file: &'static str, cap: usize, days: i64) -> Kept {
        Kept { file, cap, days, map: Mutex::new(None) }
    }

    fn read(&self, dir: Option<&Path>) -> HashMap<String, (i64, String)> {
        let mut map = HashMap::new();
        let Some(text) = dir.and_then(|d| std::fs::read_to_string(d.join(self.file)).ok()) else { return map };
        let oldest = today() - self.days;
        for line in text.lines() {
            let mut parts = line.splitn(3, '\t');
            if let (Some(day), Some(q), Some(a)) = (parts.next().and_then(|d| d.parse::<i64>().ok()), parts.next(), parts.next())
                && day >= oldest
            {
                map.insert(q.to_owned(), (day, a.to_owned()));
            }
        }
        map
    }

    /// The kept answer to each question, None where there's none (or it's too old).
    pub fn get(&self, questions: &[String]) -> Vec<Option<String>> {
        self.get_in(DIR.get().map(PathBuf::as_path), questions)
    }

    fn get_in(&self, dir: Option<&Path>, questions: &[String]) -> Vec<Option<String>> {
        let mut held = self.map.lock().unwrap();
        let map = held.get_or_insert_with(|| self.read(dir));
        let oldest = today() - self.days;
        questions.iter().map(|q| map.get(q).filter(|(day, _)| *day >= oldest).map(|(_, a)| a.clone())).collect()
    }

    /// Keeps these answers (questions and answers hold no tab or line break) and writes the file.
    pub fn put(&self, answers: Vec<(String, String)>) {
        self.put_in(DIR.get().map(PathBuf::as_path), answers);
    }

    fn put_in(&self, dir: Option<&Path>, answers: Vec<(String, String)>) {
        if answers.is_empty() {
            return;
        }
        let mut held = self.map.lock().unwrap();
        let map = held.get_or_insert_with(|| self.read(dir));
        let day = today();
        for (q, a) in answers {
            if !q.contains(['\t', '\n', '\r']) && !a.contains(['\t', '\n', '\r']) {
                map.insert(q, (day, a));
            }
        }
        if map.len() > self.cap {
            let mut by_age: Vec<(i64, String)> = map.iter().map(|(q, (d, _))| (*d, q.clone())).collect();
            by_age.sort();
            for (_, q) in by_age.into_iter().take(map.len() - self.cap) {
                map.remove(&q);
            }
        }
        let Some(dir) = dir else { return };
        let mut text = String::new();
        for (q, (d, a)) in map.iter() {
            text.push_str(&format!("{d}\t{q}\t{a}\n"));
        }
        // Written beside and renamed, so a stop halfway leaves the old file.
        let tmp = dir.join(format!("{}.new", self.file));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join(self.file));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let k = Kept::new("answers", 3, 30);
        let q = |s: &str| vec![s.to_owned()];
        assert_eq!(k.get_in(Some(dir.path()), &q("a")), vec![None]);
        k.put_in(Some(dir.path()), vec![("a".into(), "1".into()), ("b".into(), "[2,3]".into()), ("bad\tkey".into(), "x".into())]);
        assert_eq!(k.get_in(Some(dir.path()), &["a".into(), "b".into(), "bad\tkey".into()]), vec![Some("1".into()), Some("[2,3]".into()), None]);
        // Another start of the app reads the file.
        let again = Kept::new("answers", 3, 30);
        assert_eq!(again.get_in(Some(dir.path()), &q("b")), vec![Some("[2,3]".into())]);
        // Past the cap, the count stays at the cap.
        again.put_in(Some(dir.path()), vec![("c".into(), "3".into()), ("d".into(), "4".into())]);
        let have = again.get_in(Some(dir.path()), &["a".into(), "b".into(), "c".into(), "d".into()]);
        assert_eq!(have.iter().flatten().count(), 3);
        // An answer older than its days isn't used.
        std::fs::write(dir.path().join("old"), format!("{}\tq\tstale\n{}\tr\tfresh\n", today() - 31, today() - 29)).unwrap();
        let old = Kept::new("old", 10, 30);
        assert_eq!(old.get_in(Some(dir.path()), &["q".into(), "r".into()]), vec![None, Some("fresh".into())]);
        // With no folder, memory only.
        let mem = Kept::new("none", 10, 30);
        mem.put_in(None, vec![("a".into(), "1".into())]);
        assert_eq!(mem.get_in(None, &q("a")), vec![Some("1".into())]);
    }
}
