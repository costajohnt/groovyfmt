//! The files a run processes: the directory walk, each file's config, and running work
//! over them on all cores.

use crate::config::{self, Config, Resolver};
use crate::display_path;
use crate::output::{die, shown};
use std::collections::HashMap;
use std::fs::FileType;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// Set when a directory couldn't be read during the walk, or an argument was refused; the
/// run then exits 2.
pub static WALK_FAILED: AtomicBool = AtomicBool::new(false);
/// `-v`: report each directory a walk skips.
pub static WALK_VERBOSE: AtomicBool = AtomicBool::new(false);

/// The config governing each file to process.
pub type Configs = HashMap<PathBuf, Arc<Config>>;

/// Paths named on the command line are taken as given (a named symlink is followed).
/// Below them, symlinks are never followed, so a link cycle can't loop the walk and a link
/// out of the tree can't make us read or rewrite files elsewhere; only regular files count.
/// Whether a path is excluded is up to the config governing its directory, so a nested
/// config is never read when its parent's excludes the directory holding it. A config that
/// failed to load is fatal only once something needs it.
fn walk(p: &Path, out: &mut Vec<(PathBuf, Arc<Config>)>, res: &mut Resolver) {
    let Ok(meta) = std::fs::metadata(p) else {
        return;
    };
    if !meta.is_dir() && !meta.is_file() {
        return;
    }
    // an argument also answers to the configs above its own, as in a walk from there
    if res.excluded(p).unwrap_or_else(|e| die(e)) {
        return;
    }
    let cfg = res.of(p).unwrap_or_else(|e| die(e));
    if cfg.excluded(p) {
        return;
    }
    let mut take = |f: &Path, cfg: &Arc<Config>| {
        // `./src/A.groovy` reads as `src/A.groovy`, as in git and cargo output
        out.push((f.strip_prefix(".").unwrap_or(f).to_path_buf(), cfg.clone()));
    };
    if meta.is_file() {
        return take(p, &cfg);
    }
    let skipped = |d: &Path, why: &str| {
        if WALK_VERBOSE.load(Ordering::Relaxed) {
            eprintln!(
                "skipped dir {}: {why}",
                shown(d.strip_prefix(".").unwrap_or(d))
            );
        }
    };
    let unreadable = |d: &Path, e: &std::io::Error| {
        eprintln!("groovyfmt: {}: {e}", shown(d));
        WALK_FAILED.store(true, Ordering::Relaxed);
    };
    descend(p, res, usize::MAX, &mut |found, cfg| {
        match (found, cfg) {
            (Found::File(f), Ok(cfg)) => take(&f, cfg),
            (Found::Skipped(d, why), _) => skipped(&d, why),
            (Found::Unreadable(d, e), _) => unreadable(&d, &e),
            // its config is broken, which matters if it holds anything to walk
            (Found::Nested(d), Err(e)) => match entries(&d) {
                Err(e) => unreadable(&d, &e),
                Ok(entries) => {
                    for (path, kind) in entries {
                        match crate::skipped_dir(&path).filter(|_| kind.is_dir()) {
                            Some(why) => skipped(&path, why),
                            None if kind.is_dir()
                                || (kind.is_file() && crate::is_walked_file(&path)) =>
                            {
                                die(e)
                            }
                            None => {}
                        }
                    }
                }
            },
            (Found::File(_), Err(_)) | (Found::Nested(_), Ok(_)) => {}
        }
        true
    });
}

/// What a walk comes across below a directory (`below`).
pub enum Found {
    /// A regular file with a name a walk takes, not excluded
    File(PathBuf),
    /// A directory a walk leaves alone, and why
    Skipped(PathBuf, &'static str),
    /// A directory that can't be listed
    Unreadable(PathBuf, std::io::Error),
    /// A directory with a config file of its own, not looked into
    Nested(PathBuf),
}

/// What `descend` calls: whether to go on.
type See<'a> = dyn FnMut(Found, Result<&Arc<Config>, &str>) -> bool + 'a;

/// Calls `see` with what is below `dir`, itself a directory, in the order of a walk that takes
/// each directory's entries by name, and the config governing it, until `see` returns false.
/// A directory whose own config can't be read is given as `Nested`, with the error.
/// Past `max` files the walk may leave some out.
pub fn descend(dir: &Path, res: &mut Resolver, max: usize, see: &mut See) -> bool {
    let cfg = match res.inside(dir) {
        Ok(cfg) => cfg,
        Err(e) => return see(Found::Nested(dir.to_path_buf()), Err(&e)),
    };
    // One tree of directories under one config at a time: configs are read, and warned about,
    // in the order of the walk.
    below(dir, &cfg, max).into_iter().all(|found| match found {
        Found::Nested(d) => descend(&d, res, max, see),
        found => see(found, Ok(&cfg)),
    })
}

/// What `dir` holds, by name, and what each entry is: a symlink is one, whatever it points
/// to. The type comes with the listing on most file systems, without asking for each file.
fn entries(dir: &Path) -> std::io::Result<Vec<(PathBuf, FileType)>> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| Some((e.file_name(), e.file_type().ok()?)))
        .collect();
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(entries
        .into_iter()
        .map(|(name, kind)| (dir.join(name), kind))
        .collect())
}

/// What is in one directory: something found, or a directory to list, by its number.
enum Item {
    Found(Found),
    Dir(usize),
}

/// The directories still to list, with their numbers.
#[derive(Default)]
struct Todo {
    dirs: Vec<(usize, PathBuf)>,
    /// Those, and the ones being listed: at 0 the walk is over
    left: usize,
    /// A worker panicked, so `left` never gets to 0
    failed: bool,
}

/// What is below `dir`, governed by `cfg`, in walk order. The directories are listed on every
/// core, since a large project has tens of thousands. Once `max` files are found the rest are
/// left out.
fn below(dir: &Path, cfg: &Config, max: usize) -> Vec<Found> {
    let numbers = AtomicUsize::new(1);
    let files = AtomicUsize::new(0);
    let list = |n: usize, dir: PathBuf| {
        let (mut items, mut dirs) = (Vec::new(), Vec::new());
        if files.load(Ordering::Relaxed) > max {
            return (items, dirs);
        }
        let entries = match entries(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                items.push(Item::Found(Found::Unreadable(dir, e)));
                return (items, dirs);
            }
        };
        // below the first, a directory with a config of its own is left to `descend`
        let own = |(e, _): &(PathBuf, FileType)| {
            e.file_name()
                .is_some_and(|n| config::FILE_NAMES.iter().any(|c| n == *c))
        };
        if n > 0 && entries.iter().any(own) {
            items.push(Item::Found(Found::Nested(dir)));
            return (items, dirs);
        }
        for (p, kind) in entries {
            if kind.is_dir() {
                if let Some(why) = crate::skipped_dir(&p) {
                    items.push(Item::Found(Found::Skipped(p, why)));
                } else if !cfg.excluded(&p) {
                    let n = numbers.fetch_add(1, Ordering::Relaxed);
                    items.push(Item::Dir(n));
                    dirs.push((n, p));
                }
            } else if kind.is_file() && crate::is_walked_file(&p) && !cfg.excluded(&p) {
                files.fetch_add(1, Ordering::Relaxed);
                items.push(Item::Found(Found::File(p)));
            }
        }
        (items, dirs)
    };
    let todo = Mutex::new(Todo {
        dirs: vec![(0, dir.to_path_buf())],
        left: 1,
        failed: false,
    });
    let ready = Condvar::new();
    let lock = || todo.lock().unwrap_or_else(|e| e.into_inner());
    let work = || {
        let mut listed = Vec::new();
        let mut t = lock();
        loop {
            if t.left == 0 || t.failed {
                return listed;
            }
            let Some((n, dir)) = t.dirs.pop() else {
                t = ready.wait(t).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            drop(t);
            let job = std::panic::AssertUnwindSafe(|| list(n, dir));
            let (items, dirs) = std::panic::catch_unwind(job).unwrap_or_else(|panic| {
                lock().failed = true;
                ready.notify_all();
                std::panic::resume_unwind(panic)
            });
            listed.push((n, items));
            t = lock();
            t.left += dirs.len();
            t.left -= 1;
            if t.left == 0 || dirs.len() > 1 {
                ready.notify_all();
            }
            t.dirs.extend(dirs);
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut by_number: HashMap<usize, Vec<Item>> = std::thread::scope(|s| {
        let handles: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
        let mine = work();
        let others = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)));
        mine.into_iter().chain(others).collect()
    });
    let mut out = Vec::new();
    let mut open = vec![by_number.remove(&0).unwrap_or_default().into_iter()];
    while let Some(items) = open.last_mut() {
        match items.next() {
            Some(Item::Found(found)) => out.push(found),
            Some(Item::Dir(n)) => open.push(by_number.remove(&n).unwrap_or_default().into_iter()),
            None => {
                open.pop();
            }
        }
    }
    out
}

/// The files to process, named as the user typed them, and for each symlink to a file named
/// on the command line, the file it points to. That file is the one read and rewritten, so
/// the link stays a link; resolving it once here means a link retargeted later can't
/// redirect the write. Only the final component is checked again at write time (both write
/// paths refuse a symlink there); the directories above it are not pinned, which needs a
/// concurrent local attacker, as in the audit's accepted risk.
///
/// With `write`, an argument that is itself a symlink to somewhere outside the working
/// directory is refused (exit 2): `groovyfmt *` or `git ls-files` in an untrusted checkout
/// can hand us a committed link as an argument, but not a path beneath one. So only the
/// argument's own last component is checked; `../other-project`, absolute paths and paths
/// through a symlinked parent (`/tmp` on macOS) are the user's own choice.
pub fn collect(
    paths: &[PathBuf],
    res: &mut Resolver,
    write: bool,
) -> (Vec<PathBuf>, HashMap<PathBuf, PathBuf>, Configs) {
    let mut files = Vec::new();
    let mut links = HashMap::new();
    let cwd = std::fs::canonicalize(".").ok();
    for p in paths {
        if !p.exists() {
            die(format!("{}: no such file or directory", display_path(p)));
        }
        // components() drops a trailing `/` or `/.`, which would make the link resolve
        let last: PathBuf = p.components().collect();
        if write && last.is_symlink() {
            let real = std::fs::canonicalize(p)
                .unwrap_or_else(|e| die(format!("{}: {e}", display_path(p))));
            if cwd.as_ref().is_none_or(|c| !real.starts_with(c)) {
                eprintln!(
                    "groovyfmt: {}: symlink target is outside the working directory, not formatted",
                    shown(p)
                );
                WALK_FAILED.store(true, Ordering::Relaxed);
                continue;
            }
        }
        let n = files.len();
        walk(p, &mut files, res);
        if files.len() > n && p.is_symlink() && p.is_file() {
            match std::fs::canonicalize(p) {
                // excluding the target excludes it under any name
                Ok(real) if res.excluded(&real).unwrap_or_else(|e| die(e)) => files.truncate(n),
                Ok(real) => {
                    links.insert(files[n].0.clone(), real);
                }
                Err(e) => die(format!("{}: {e}", display_path(p))),
            }
        }
    }
    // overlapping arguments (`. src`, a file named twice or spelled differently) and hard
    // links to one file (#272): each file once, first-seen order. A file is its (device,
    // inode) on unix; elsewhere (std's Windows file index is unstable) and when metadata
    // fails, its canonical path, which can't see hard links.
    let mut seen = std::collections::HashSet::new();
    let (paths, cfgs): (Vec<PathBuf>, Vec<_>) = files.into_iter().unzip();
    // one file has nothing to be the same as
    let ids = if paths.len() > 1 {
        par_map(&paths, |f| Ok(identity(f)))
    } else {
        paths
            .iter()
            .map(|f| Ok(Identity::Path(f.clone())))
            .collect()
    };
    let (mut files, mut by_file) = (Vec::new(), Configs::new());
    for ((f, cfg), id) in paths.into_iter().zip(cfgs).zip(ids) {
        if seen.insert(id.unwrap_or_else(|_| Identity::Path(f.clone()))) {
            by_file.insert(f.clone(), cfg);
            files.push(f);
        }
    }
    (files, links, by_file)
}

/// What makes two names one file (see `collect`).
#[derive(PartialEq, Eq, Hash)]
enum Identity {
    #[cfg(unix)]
    Node(u64, u64),
    Path(PathBuf),
}

fn identity(f: &Path) -> Identity {
    #[cfg(unix)]
    if let Ok(m) = std::fs::metadata(f) {
        use std::os::unix::fs::MetadataExt;
        return Identity::Node(m.dev(), m.ino());
    }
    Identity::Path(std::fs::canonicalize(f).unwrap_or_else(|_| f.to_path_buf()))
}

/// Run `f` over every file on all cores; results come back in input order. A panic while
/// handling one file becomes that file's error instead of aborting the whole run.
pub fn par_map<T: Send>(
    files: &[PathBuf],
    f: impl Fn(&Path) -> Result<T, String> + Sync,
) -> Vec<Result<T, String>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(files.len().max(1));
    let mut out: Vec<Option<Result<T, String>>> = files.iter().map(|_| None).collect();
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = files.get(i) else { break };
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(path)))
                            .unwrap_or_else(|_| {
                                Err(format!("{}: internal error, please report", shown(path)))
                            });
                        mine.push((i, r));
                    }
                    mine
                })
            })
            .collect();
        for h in handles {
            // a worker that died outside catch_unwind took its results with it
            for (i, r) in h.join().unwrap_or_default() {
                out[i] = Some(r);
            }
        }
    });
    out.into_iter()
        .zip(files)
        .map(|(r, path)| {
            r.unwrap_or_else(|| Err(format!("{}: internal error, please report", shown(path))))
        })
        .collect()
}

/// Run `f` for each of `0..n` on all cores, each worker with an accumulator of its own that
/// starts as `init()` and sees rising numbers. The accumulators, `None` for a worker that
/// panicked.
pub fn par_fold<A: Send>(
    n: usize,
    init: impl Fn() -> A + Sync,
    f: impl Fn(&mut A, usize) + Sync,
) -> Vec<Option<A>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(n.max(1));
    std::thread::scope(|s| {
        let work = || {
            let mut acc = init();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    return acc;
                }
                f(&mut acc, i);
            }
        };
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        handles.into_iter().map(|h| h.join().ok()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn par_map_turns_a_panic_into_that_files_error() {
        let files: Vec<PathBuf> = (0..20)
            .map(|i| PathBuf::from(format!("F{i}.groovy")))
            .collect();
        let r = par_map(&files, |p| {
            if p == Path::new("F7.groovy") {
                panic!("boom");
            }
            Ok(p.display().to_string())
        });
        assert_eq!(r.len(), files.len());
        for (f, r) in files.iter().zip(&r) {
            if f == Path::new("F7.groovy") {
                assert_eq!(
                    r,
                    &Err("F7.groovy: internal error, please report".to_string())
                );
            } else {
                assert_eq!(r, &Ok(f.display().to_string()));
            }
        }
    }

    #[test]
    fn a_walk_finds_everything_in_order() {
        let root = std::env::temp_dir().join(format!("groovyfmt-walk-{}", std::process::id()));
        let mut want = Vec::new();
        // files before, between and after directories by name, in more directories than cores
        for a in 0..12 {
            for b in ["a", "c"] {
                let dir = root.join(format!("d{a:02}")).join(b);
                std::fs::create_dir_all(dir.join(".hidden")).unwrap();
                for f in ["0.groovy", "sub.groovy", "x.txt"] {
                    std::fs::write(dir.join(f), "").unwrap();
                }
                want.extend([dir.join("0.groovy"), dir.join("sub.groovy")]);
            }
            let between = root.join(format!("d{a:02}")).join("b.groovy");
            std::fs::write(&between, "").unwrap();
            want.insert(want.len() - 2, between);
        }
        std::fs::write(root.join("d03/a/.groovyfmt.toml"), "exclude = [\"0*\"]\n").unwrap();
        want.retain(|f| *f != root.join("d03/a/0.groovy"));
        let found = |max: usize| {
            let (mut files, mut hidden) = (Vec::new(), 0);
            let mut res = Resolver::new(None, None);
            descend(&root, &mut res, max, &mut |f, _| {
                match f {
                    Found::File(f) => files.push(f),
                    Found::Skipped(_, why) => hidden += usize::from(why == "hidden"),
                    Found::Unreadable(..) | Found::Nested(_) => panic!("not in this tree"),
                }
                true
            });
            (files, hidden)
        };
        assert_eq!(found(usize::MAX), (want, 24));
        // over the most wanted, some may be left out, but not so many that it looks complete
        assert!(found(5).0.len() > 5);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn par_fold_takes_each_number_once_and_reports_a_panic() {
        let sum = |acc: &mut Vec<usize>, i| acc.push(i);
        let parts = par_fold(1_000, Vec::new, sum);
        let mut all: Vec<usize> = Vec::new();
        for part in parts {
            let part = part.unwrap();
            assert!(part.is_sorted());
            all.extend(part);
        }
        all.sort_unstable();
        assert_eq!(all, (0..1_000).collect::<Vec<_>>());
        let parts = par_fold(20, Vec::new, |acc, i| {
            assert!(i != 7, "boom");
            sum(acc, i);
        });
        assert_eq!(parts.iter().filter(|p| p.is_none()).count(), 1);
        assert!(
            par_fold(0, Vec::new, sum)
                .into_iter()
                .flatten()
                .flatten()
                .next()
                .is_none()
        );
    }

    #[test]
    fn par_map_keeps_results_with_their_files_when_a_worker_dies() {
        // a panic payload that panics again when dropped kills its worker outside catch_unwind
        struct Bomb;
        impl Drop for Bomb {
            fn drop(&mut self) {
                panic!("dropped");
            }
        }
        let files: Vec<PathBuf> = (0..200)
            .map(|i| PathBuf::from(format!("F{i}.groovy")))
            .collect();
        let r = par_map(&files, |p| {
            if p == Path::new("F3.groovy") {
                std::panic::panic_any(Bomb);
            }
            Ok(p.display().to_string())
        });
        assert_eq!(r.len(), files.len());
        let lost = Err("F3.groovy: internal error, please report".to_string());
        assert_eq!(r[3], lost);
        for (f, r) in files.iter().zip(&r) {
            // the dead worker's other files are errors too; the rest keep their own results
            let mine = Ok(f.display().to_string());
            let error = Err(format!("{}: internal error, please report", f.display()));
            assert!(*r == mine || *r == error, "{f:?}: {r:?}");
        }
    }
}
