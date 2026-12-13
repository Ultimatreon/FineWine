//! Driver-compile poison: the shader that killed the host's compiler is
//! never asked the same question again.
//!
//! When a host driver's shader compiler dies on a program of ours —
//! `amdxc64.dll` writing through a garbage pointer during
//! `ID3D12Device::CreatePipelineState`, say — the crash is deterministic per
//! program and driver: the same translated shader fed to the same driver
//! crashes the same way every run, and each run loses the whole process.
//! The launcher's advice to update the driver and clear the cache is the
//! manual form of what this module automates per shader:
//!
//! - The pipeline worker sets an in-flight marker ([`CompileGuard`]) naming
//!   every console shader hash the host pipeline it is making is built from.
//! - The first-chance exception reporter ([`note_fatal`], called from the
//!   vectored handler the loader already installs) sees a fatal exception on
//!   a thread with the marker set and appends one line per shader to a
//!   `poison-v1-pending-<pid>.tsv` beside the pipeline cache: one append,
//!   one flush, no locks, before the process goes down.
//! - The next run opens [`Poison`], folds the pending lines into
//!   `poison-v1.tsv` and answers per shader hash:
//!   count 0 nothing; count 1 the program is re-translated on the alternate
//!   emit path (the per-program form of what `LARP_AMD_FAST_FP` does
//!   process-wide — flipping LLVM fast-fp flags and the rsqrt rewrites makes
//!   different DXIL, and different DXIL is different machine code through the
//!   driver's broken corner); count 2 or more the host pipeline is refused
//!   without reaching the driver — the draw drops as one pipeline that
//!   cannot be made, the count of which the layer already keeps, and a log
//!   line names the shader and the driver instead of a crash.
//! - An entry is keyed by shader hash *and* driver string: a driver update
//!   un-poisons every shader at once (again the launcher advice, now
//!   automatic), and entries older than [`TTL_DAYS`] days are pruned.
//!
//! The file is tab-separated, one line per entry, rewritten whole through a
//! temporary that is renamed over it (a file under the entry's name is
//! always whole, the way `pipeline::blobs` writes its entries):
//!
//! ```text
//! hash16 driver count first-seen last-seen stage fault-code fault-site
//! ```
//!
//! Pending lines carry the same fields without `count`/`last-seen`, and a
//! line that fails to parse is skipped, not fatal — a pending line torn by
//! the very crash it is recording costs nothing.
//!
//! What this module is *not*: it does not decide policy. It counts crashes
//! and hands out the level; the ladder that turns levels into action lives
//! with the pipeline that acts on it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The merged entries' name beside the pipeline cache.
const FILE: &str = "poison-v1.tsv";
/// The crash appends' name pattern: `poison-v1-pending-<pid>.tsv`.
const PENDING: &str = "poison-v1-pending";
/// Days after which an entry is taken as stale and pruned.
const TTL_DAYS: u64 = 180;
/// Count at which the host pipeline is refused outright (draw dropped)
/// rather than retried on another form.
const REFUSE_AT: u32 = 2;

/// The cache folder poison is kept in. Set once the pipeline cache folder is
/// known ([`use_cache`]); a `None` root has [`note_fatal`] note nothing.
static ROOT: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);
/// The driver string poison is keyed by (its own words, not ours). Set once
/// the host adapter is known.
static DRIVER: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// Keeps poison in `dir` from now on ([`Poison::open`] does the rest).
pub fn use_cache(dir: PathBuf) {
    *ROOT.write().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

/// Keys poison by this driver string (the adapter and its UMD version, as
/// the layer logs them) from now on.
pub fn set_driver(driver: String) {
    *DRIVER.write().unwrap_or_else(|e| e.into_inner()) = Some(driver);
}

/// The root set by [`use_cache`], if any.
fn root() -> Option<PathBuf> {
    ROOT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The driver set by [`set_driver`], "unknown" if none was yet.
fn driver() -> String {
    DRIVER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| "unknown".to_owned())
}

/// One poisoned shader: how many times its host pipeline's compile has
/// crashed this driver, and where it last did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The console shader hash this is about (16 hex digits, as logged).
    pub hash: u64,
    /// The driver string it is keyed by.
    pub driver: String,
    /// Crashes counted for this pair.
    pub count: u32,
    /// Unix seconds of the first crash.
    pub first: u64,
    /// Unix seconds of the last crash.
    pub last: u64,
    /// The stage the shader was translated for ("compute", "pixel", ...).
    pub stage: String,
    /// The exception code, as hex without `0x`.
    pub code: String,
    /// The faulting site as the reporter locates it ("amdxc64.dll+0xd5aab0").
    pub site: String,
}

impl Entry {
    /// The line it keeps in the file.
    fn line(&self) -> String {
        format!(
            "{:016x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.hash,
            self.driver,
            self.count,
            self.first,
            self.last,
            self.stage,
            self.code,
            self.site
        )
    }
}

/// The action a level asks for, as the pipeline takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Nothing known: the normal path.
    None,
    /// One crash counted: translate the program on the alternate emit path.
    Alternate,
    /// Two or more: refuse the host pipeline; the draw drops with a log
    /// line instead of a crash.
    Refused,
}

/// The action `count` crashes ask for.
pub fn choice_for(count: u32) -> Choice {
    match count {
        0 => Choice::None,
        1 => Choice::Alternate,
        _ => Choice::Refused,
    }
}

/// The merged poison of a cache folder.
#[derive(Debug)]
pub struct Poison {
    dir: PathBuf,
    map: HashMap<(u64, String), Entry>,
}

impl Poison {
    /// Reads `dir/poison-v1.tsv`, folds every `poison-v1-pending-*.tsv` into
    /// it (counts summed, `last` taken as now) and rewrites the file whole;
    /// pending files that folded are removed. Stale entries (past
    /// [`TTL_DAYS`], or of an unparsable line) are dropped. `dir` need not
    /// exist: nothing is written until a crash is noted.
    pub fn open(dir: &Path) -> std::io::Result<Poison> {
        let file = dir.join(FILE);
        let mut map = read(&file);
        let mut folded = false;
        if let Ok(list) = fs::read_dir(dir) {
            for entry in list.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with(PENDING) || !name.ends_with(".tsv") {
                    continue;
                }
                for line in lines(&entry.path()) {
                    if let Some(pending) = parse_pending(&line) {
                        folded = true;
                        bump(&mut map, pending);
                    }
                }
                let _ = fs::remove_file(entry.path());
            }
        }
        let now = unix();
        map.retain(|_, e| now.saturating_sub(e.last) < TTL_DAYS * 86_400);
        let mut poison = Poison {
            dir: dir.to_owned(),
            map,
        };
        if folded {
            poison.write()?;
        }
        Ok(poison)
    }

    /// The crash count keyed by the given driver for `hash` (0: nothing).
    pub fn level(&self, hash: u64) -> u32 {
        self.map.get(&(hash, driver())).map_or(0, |e| e.count)
    }

    /// The action for `hash` under the current driver.
    pub fn choice(&self, hash: u64) -> Choice {
        choice_for(self.level(hash))
    }

    /// The hashes at count 1: to be translated on the alternate emit path.
    pub fn alternates(&self) -> Vec<u64> {
        self.map
            .values()
            .filter(|e| e.driver == driver() && e.count == 1)
            .map(|e| e.hash)
            .collect()
    }

    /// The hashes at count [`REFUSE_AT`] or more: whose host pipeline is
    /// refused without reaching the driver.
    pub fn refused(&self) -> Vec<u64> {
        self.map
            .values()
            .filter(|e| e.driver == driver() && e.count >= REFUSE_AT)
            .map(|e| e.hash)
            .collect()
    }

    /// The entries as they are, forensics for a log.
    pub fn entries(&self) -> Vec<&Entry> {
        let mut all: Vec<&Entry> = self.map.values().collect();
        all.sort_by_key(|e| (e.driver.clone(), e.hash));
        all
    }

    /// Notes a crash on `hash` in-process (the count a crash's pending line
    /// would bump) and writes the file: for a test, or a fault seen and
    /// contained by something other than the reporter.
    pub fn record(&mut self, hash: u64, stage: &str, code: u32, site: &str) {
        let now = unix();
        let driver = driver();
        let entry = self
            .map
            .entry((hash, driver.clone()))
            .or_insert_with(|| Entry {
                hash,
                driver,
                count: 0,
                first: now,
                last: now,
                stage: stage.to_owned(),
                code: format!("{code:08x}"),
                site: site.to_owned(),
            });
        entry.count += 1;
        entry.last = now;
        let _ = self.write();
    }

    /// Writes the entries whole, through a temporary that is renamed over
    /// the file: a file under the entry's name is always whole.
    fn write(&self) -> std::io::Result<()> {
        let file = self.dir.join(FILE);
        fs::create_dir_all(&self.dir)?;
        let mut text = String::new();
        for entry in self.entries() {
            let _ = write!(text, "{}", entry.line());
        }
        let temp = self.dir.join(format!("{FILE}.new"));
        fs::write(&temp, text)?;
        match fs::rename(&temp, &file) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = fs::remove_file(&temp);
                Err(e)
            }
        }
    }
}

/// The shaders a host pipeline is being made from, on this thread, until the
/// guard is dropped: what a fatal exception on it is blamed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InFlight {
    /// The console shader hash (16 hex digits, as logged).
    pub hash: u64,
    /// The stage it was translated for.
    pub stage: &'static str,
}

thread_local! {
    static IN_FLIGHT: RefCell<Vec<InFlight>> = const { RefCell::new(Vec::new()) };
}

/// Sets the in-flight markers and clears them when dropped: the pipeline
/// worker holds one around the host pipeline's creation.
pub struct CompileGuard(());

impl CompileGuard {
    /// Marks `shaders` in flight for as long as the guard is held.
    pub fn begin(shaders: impl IntoIterator<Item = InFlight>) -> CompileGuard {
        IN_FLIGHT.with(|set| {
            let mut set = set.borrow_mut();
            set.clear();
            set.extend(shaders);
        });
        CompileGuard(())
    }
}

impl Drop for CompileGuard {
    fn drop(&mut self) {
        IN_FLIGHT.with(|set| set.borrow_mut().clear());
    }
}

/// Notes a fatal exception on this thread: appends one pending line per
/// in-flight shader, the marker emptied after, so the first-chance report
/// and the unhandled report of one crash count once. Returns whether
/// anything was noted. Called from the exception reporter; nothing happens
/// without an in-flight marker (title code's own crashes are none of ours)
/// or a root set by [`use_cache`].
pub fn note_fatal(code: u32, site: &str) -> bool {
    let Some(dir) = root() else { return false };
    let driver = driver();
    let now = unix();
    let noted = IN_FLIGHT.with(|set| {
        let mut set = set.borrow_mut();
        let empty = set.is_empty();
        let lines: Vec<String> = if empty {
            Vec::new()
        } else {
            set.iter()
                .map(|s| {
                    format!(
                        "{:016x}\t{}\t{}\t{}\t{:08x}\t{}\n",
                        s.hash, driver, now, s.stage, code, site
                    )
                })
                .collect()
        };
        set.clear();
        lines
    });
    if noted.is_empty() {
        return false;
    }
    let file = dir.join(format!("{PENDING}-{}.tsv", std::process::id()));
    // One append, one flush, no locks: the process may be dying.
    let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&file) else {
        return true;
    };
    for line in &noted {
        let _ = f.write_all(line.as_bytes());
    }
    let _ = f.flush();
    true
}

/// Unix seconds now.
fn unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The file's lines that parse.
fn lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The entries in a poison file as written.
fn read(file: &Path) -> HashMap<(u64, String), Entry> {
    let mut map = HashMap::new();
    for line in lines(file) {
        if let Some(entry) = parse_entry(&line) {
            map.insert((entry.hash, entry.driver.clone()), entry);
        }
    }
    map
}

/// A merged line: `hash driver count first last stage code site`.
fn parse_entry(line: &str) -> Option<Entry> {
    let mut it = line.split('\t');
    let hash = u64::from_str_radix(it.next()?, 16).ok()?;
    let driver = clean(it.next()?);
    let count: u32 = it.next()?.parse().ok()?;
    let first: u64 = it.next()?.parse().ok()?;
    let last: u64 = it.next()?.parse().ok()?;
    let stage = clean(it.next()?);
    let code = clean(it.next()?);
    let site = clean(it.next()?);
    (count > 0 && first <= last).then(|| Entry {
        hash,
        driver,
        count,
        first,
        last,
        stage,
        code,
        site,
    })
}

/// A pending line: `hash driver first stage code site`.
fn parse_pending(line: &str) -> Option<(u64, String, u64, String, String, String)> {
    let mut it = line.split('\t');
    let hash = u64::from_str_radix(it.next()?, 16).ok()?;
    let driver = clean(it.next()?);
    let first: u64 = it.next()?.parse().ok()?;
    let stage = clean(it.next()?);
    let code = clean(it.next()?);
    let site = clean(it.next()?);
    Some((hash, driver, first, stage, code, site))
}

/// A field as kept in an entry: no tabs of its own (a driver string is words,
/// but the file stays one line per entry regardless).
fn clean(field: &str) -> String {
    field.replace('\t', " ").trim().to_owned()
}

/// Folds one pending crash into the map.
fn bump(
    map: &mut HashMap<(u64, String), Entry>,
    pending: (u64, String, u64, String, String, String),
) {
    let (hash, driver, first, stage, code, site) = pending;
    let entry = map.entry((hash, driver.clone())).or_insert_with(|| Entry {
        hash,
        driver,
        count: 0,
        first,
        last: first,
        stage,
        code,
        site,
    });
    entry.count += 1;
    entry.last = entry.last.max(first);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The globals the module keys by are process-wide, so the tests take
    /// turns holding this.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A scratch root with the globals pointed at it. The lock is taken
    /// before the globals are written: a test queued behind it must not
    /// reset them while this one runs.
    fn setup(tag: &str) -> (std::sync::MutexGuard<'_, ()>, PathBuf) {
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let dir =
            std::env::temp_dir().join(format!("larp-poison-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        use_cache(dir.clone());
        set_driver("AMD Radeon RX 6600 (32.0.12001)".to_owned());
        (turn, dir)
    }

    #[test]
    fn nothing_noted_without_a_marker() {
        let (_turn, dir) = setup("no-marker");
        assert!(!note_fatal(0xC000_0005, "amdxc64.dll+0xd5aab0"));
        let pending: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(PENDING))
            .collect();
        assert!(pending.is_empty(), "no marker, no pending file");
    }

    #[test]
    fn one_crash_is_noted_once_and_escalates_over_runs() {
        let (_turn, dir) = setup("escalate");
        let shader = InFlight {
            hash: 0x00eae3498e6553af,
            stage: "compute",
        };
        {
            let _g = CompileGuard::begin([shader]);
            assert!(note_fatal(0xC000_0005, "amdxc64.dll+0xd5aab0"));
            // The unhandled-exception pass of the same crash: noted once.
            assert!(!note_fatal(0xC000_0005, "amdxc64.dll+0xd5aab0"));
        }
        let pending = dir.join(format!("{PENDING}-{}.tsv", std::process::id()));
        let text = fs::read_to_string(&pending).unwrap();
        assert_eq!(text.lines().count(), 1, "one line, one crash: {text}");
        // Next run: folded in, level 1, the alternate emit path.
        let poison = Poison::open(&dir).unwrap();
        assert_eq!(poison.level(0x00eae3498e6553af), 1);
        assert_eq!(poison.choice(0x00eae3498e6553af), Choice::Alternate);
        assert!(!pending.exists(), "folded pending removed");
        // The crash's two fields came through.
        let entries = poison.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].site, "amdxc64.dll+0xd5aab0");
        assert_eq!(entries[0].code, "c0000005");
        // A second crash, a third run: refused, without the driver asked.
        let mut poison = Poison::open(&dir).unwrap();
        poison.record(
            0x00eae3498e6553af,
            "compute",
            0xC000_0005,
            "amdxc64.dll+0xd5aab0",
        );
        let poison = Poison::open(&dir).unwrap();
        assert_eq!(poison.level(0x00eae3498e6553af), 2);
        assert_eq!(poison.choice(0x00eae3498e6553af), Choice::Refused);
        assert_eq!(poison.refused(), vec![0x00eae3498e6553af]);
    }

    #[test]
    fn every_shader_of_the_pipeline_is_blamed() {
        let (_turn, dir) = setup("all-stages");
        let shaders = [
            InFlight {
                hash: 1,
                stage: "vertex",
            },
            InFlight {
                hash: 2,
                stage: "pixel",
            },
        ];
        {
            let _g = CompileGuard::begin(shaders);
            assert!(note_fatal(0xC000_0005, "amdxc64.dll+0xd5aab0"));
        }
        let poison = Poison::open(&dir).unwrap();
        for (hash, stage) in [(1, "vertex"), (2, "pixel")] {
            assert_eq!(poison.level(hash), 1, "shader {hash} poisoned");
            assert_eq!(
                poison
                    .entries()
                    .iter()
                    .find(|e| e.hash == hash)
                    .unwrap()
                    .stage,
                stage
            );
        }
    }

    #[test]
    fn a_driver_update_un_poisons() {
        let (_turn, dir) = setup("driver-change");
        let mut poison = Poison::open(&dir).unwrap();
        poison.record(0x1, "compute", 0xC000_0005, "amdxc64.dll+0xd5aab0");
        set_driver("AMD Radeon RX 6600 (33.0.13002)".to_owned());
        let poison = Poison::open(&dir).unwrap();
        assert_eq!(poison.level(0x1), 0, "another driver, nothing known");
        set_driver("AMD Radeon RX 6600 (32.0.12001)".to_owned());
        let poison = Poison::open(&dir).unwrap();
        assert_eq!(poison.level(0x1), 1, "the old driver's entry kept");
    }

    #[test]
    fn torn_lines_are_skipped_not_fatal() {
        let (_turn, dir) = setup("torn");
        let torn = dir.join(format!("{PENDING}-4242.tsv"));
        fs::write(
            &torn,
            "00eae3498e6553af\tAMD Radeon RX 6600 (32.0.12001)\t17",
        )
        .unwrap();
        let poison = Poison::open(&dir).unwrap();
        assert_eq!(poison.entries().len(), 0, "a torn line counts nothing");
        assert!(!torn.exists(), "removed all the same");
    }

    #[test]
    fn choice_for_the_counts() {
        assert_eq!(choice_for(0), Choice::None);
        assert_eq!(choice_for(1), Choice::Alternate);
        assert_eq!(choice_for(2), Choice::Refused);
        assert_eq!(choice_for(9), Choice::Refused);
    }

    #[test]
    fn entry_round_trips_through_its_line() {
        let entry = Entry {
            hash: 0x00eae3498e6553af,
            driver: "AMD Radeon RX 6600 (32.0.12001)".to_owned(),
            count: 2,
            first: 1_700_000_000,
            last: 1_700_000_010,
            stage: "compute".to_owned(),
            code: "c0000005".to_owned(),
            site: "amdxc64.dll+0xd5aab0".to_owned(),
        };
        let line = entry.line();
        assert_eq!(parse_entry(line.trim_end()), Some(entry));
        assert_eq!(parse_entry("not a line"), None);
    }

    #[test]
    fn stale_entries_are_pruned() {
        let (_turn, dir) = setup("stale");
        let file = dir.join(FILE);
        let old = Entry {
            hash: 0x2,
            driver: "AMD Radeon RX 6600 (32.0.12001)".to_owned(),
            count: 5,
            first: 100,
            last: unix() - (TTL_DAYS + 1) * 86_400,
            stage: "compute".to_owned(),
            code: "c0000005".to_owned(),
            site: "amdxc64.dll+0xd5aab0".to_owned(),
        };
        let fresh = Entry {
            hash: 0x3,
            driver: "AMD Radeon RX 6600 (32.0.12001)".to_owned(),
            count: 1,
            first: unix() - 60,
            last: unix(),
            stage: "pixel".to_owned(),
            code: "c0000005".to_owned(),
            site: "amdxc64.dll+0xd5aab0".to_owned(),
        };
        fs::write(&file, format!("{}{}", old.line(), fresh.line())).unwrap();
        let poison = Poison::open(&dir).unwrap();
        assert_eq!(poison.entries().len(), 1);
        assert_eq!(poison.entries()[0].hash, 0x3);
    }
}
