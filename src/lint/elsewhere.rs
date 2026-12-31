//! Uses of a private member from another file. Groovy doesn't enforce `private`, so a
//! private method or field can be called or read from anywhere: `it.generateMethods()`,
//! `Constants.DEFAULT_TIMEOUT`, a method of a `@Mixin` class called by the class mixing it
//! in. UnusedPrivateMethod and UnusedPrivateField look at one file, so before one of their
//! reports is kept, the rest of the project is searched for the name.
//!
//! The project is the nearest directory at or above the file holding `.git` or a config
//! file (with neither, the nearest holding `settings.gradle` or `settings.gradle.kts`), so
//! it doesn't depend on which files were named on the command line: the same file gets
//! the same answer from `--lint .`, `--lint one/File.groovy`, `--changed-since` and the
//! LSP. Its Groovy files are found as a directory walk finds them (no symlinks,
//! skipped directories and `exclude` patterns honored) and scanned once per run, only when
//! some file has a report of these rules. Matching is by name only (see `scan`). When the
//! walk hits a cap the rules stay quiet for the whole project rather than report what the
//! unscanned files might use.

use super::unused::{lcfirst, property_names};
use super::{Rule, Stamp, Violation, stamp};
use crate::config::{self, Config, Resolver};
use crate::walk::{entries, governing, par_fold, par_map};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// The most files and bytes scanned per project; past either (or a file over
/// `MAX_FILE_BYTES`), its reports are dropped.
const CAPS: (usize, u64) = (20_000, 256 * 1024 * 1024);

const RULES: [&str; 2] = ["UnusedPrivateMethod", "UnusedPrivateField"];

/// How a word appears: after `.`, `?.`, `*.`, `.&`, `.@` or `::` (`MEMBER`); as a whole
/// string (`'name'`, as `getProperty('name')` or `containsKey('name')` use it);
/// called without a receiver (`name(` or `name {`, as for a `@Mixin`, trait or `@Delegate`
/// method); as the name a type declaration declares; or otherwise.
const MEMBER: u8 = 1;
const STRING: u8 = 2;
const CALL: u8 = 4;
const BARE: u8 = 8;
const DECL: u8 = 16;

/// The projects' indexes, each built the first time a report needs it.
pub struct Projects {
    /// `--config`: its `exclude` decides for every file, as in a directory walk
    fixed: Option<Config>,
    cache: PerRoot<Index>,
    /// Each project's files, and whether the walk hit a cap
    files: PerRoot<(Vec<PathBuf>, bool)>,
    /// Which files of each project may declare a class
    classes: PerRoot<ProjectClasses>,
    /// Each project's files' own classes, with each file's `Stamp` when read. Kept by `clear`,
    /// so after a save only the files that changed are read again.
    known: Mutex<HashMap<PathBuf, Arc<Known>>>,
    /// Each directory's Gradle wrapper version and `.gradle` scripts
    gradle: super::gradle::Cache,
}

/// A value for each project, by its root, made the first time it is asked for.
type PerRoot<T> = Mutex<HashMap<PathBuf, Arc<OnceLock<T>>>>;

type Known = HashMap<PathBuf, (Stamp, Arc<FileClasses>)>;

/// What a file may declare, by its text, and what it does, by its tree. Parsing every file of
/// a project to know the superclass of the few classes a lint asks about took longer than
/// linting it, so a file is parsed only when a class it may declare is asked about.
#[derive(Default)]
struct FileClasses {
    /// The names after a `class` in the text, comments and strings included
    names: Vec<Box<str>>,
    /// A `class` is followed by a comment, so the file may declare any name
    any: bool,
    parsed: OnceLock<Classes>,
}

impl FileClasses {
    fn new(src: &str) -> FileClasses {
        let mut found = FileClasses::default();
        // what the grammar allows between two tokens, but for comments
        let blank = |c: char| c.is_whitespace() || matches!(c, '\\' | '\u{feff}');
        for (i, class) in src.match_indices("class") {
            let after = &src[i + class.len()..];
            let name = after.trim_start_matches(blank);
            if name.starts_with(['/', '#']) {
                found.any = true;
            } else if name.len() < after.len() {
                let end = name
                    .find(|c: char| {
                        blank(c)
                            || (c.is_ascii() && !c.is_ascii_alphanumeric() && !"_$".contains(c))
                    })
                    .unwrap_or(name.len());
                if end > 0 {
                    found.names.push(name[..end].into());
                }
            }
        }
        found.names.sort_unstable();
        found.names.dedup();
        found
    }

    /// The classes the file at `path` declares; none when it doesn't parse.
    fn classes(&self, path: &Path) -> &Classes {
        self.parsed.get_or_init(|| {
            let mut classes = Classes::new();
            if let Ok(src) = std::fs::read_to_string(path) {
                let tree = crate::parse(&src);
                if !tree.root_node().has_error() {
                    super::spock::classes(tree.root_node(), &src, &mut classes);
                }
            }
            classes
        })
    }
}

/// The classes of a project's files, each file parsed when a name it may declare is looked up.
#[derive(Default)]
struct ProjectClasses {
    files: Vec<(PathBuf, Arc<FileClasses>)>,
    /// For each name after a `class`, the files it is in (indexes into `files`, ascending)
    named: HashMap<Box<str>, Vec<usize>>,
    /// The files that may declare any name
    any: Vec<usize>,
}

impl ProjectClasses {
    /// The superclass of each declaration of the class `name`, if there are any.
    fn decls(&self, name: &str) -> Option<Cow<'_, [Option<Box<str>>]>> {
        let mut at = self.named.get(name).cloned().unwrap_or_default();
        at.extend(&self.any);
        at.sort_unstable();
        at.dedup();
        let sups: Vec<_> = at
            .into_iter()
            .filter_map(|i| self.files.get(i))
            .filter_map(|(path, file)| file.classes(path).get(name))
            .flatten()
            .cloned()
            .collect();
        (!sups.is_empty()).then_some(Cow::Owned(sups))
    }
}

/// Whether the class of a name is a Spock spec (`Projects::spec_base`).
type SpecBase<'a> = Box<dyn Fn(&str) -> Option<bool> + 'a>;

/// What linting one file may look up beyond it: whether a superclass declared elsewhere
/// is a Spock spec, and, through `Projects`, the cached Gradle wrapper and scripts around a
/// build script.
pub struct Context<'a> {
    pub(super) spec_base: SpecBase<'a>,
    pub(super) gradle: Option<&'a super::gradle::Cache>,
    /// The themed rules to report; all of them unless `lint::run` says otherwise.
    pub(super) themes: super::themes::On,
    /// What the config tells the rules.
    pub(super) options: &'a Options,
    /// The rules that are on together with one that asks for the opposite (`OPPOSED`), whose
    /// fixes would undo each other: they report without a fix.
    pub(super) unfixed: Vec<&'static str>,
    /// Rules that `is_off` counts as off too.
    left_out: Vec<&'static str>,
}

impl<'a> Context<'a> {
    /// `spec_base` tells whether a superclass declared elsewhere is a Spock spec; the
    /// Gradle rules read the files around a build script each time.
    pub fn new(spec_base: impl Fn(&str) -> Option<bool> + 'a) -> Context<'a> {
        Context {
            spec_base: Box::new(spec_base),
            gradle: None,
            themes: super::themes::On::ALL,
            options: &options::NONE,
            unfixed: Vec::new(),
            left_out: Vec::new(),
        }
    }

    /// The same for a config: its options, and of the themed rules those it has on.
    pub fn for_config(self, cfg: &'a crate::config::Config) -> Context<'a> {
        // which judges a suppression of a rule that is off too
        let all = cfg.rule_enabled("UnusedSuppression");
        Context {
            options: &cfg.options,
            themes: if all {
                self.themes
            } else {
                super::themes::On::new(|r| cfg.on(r))
            },
            unfixed: super::OPPOSED
                .iter()
                .filter(|pair| pair.iter().all(|r| cfg.rule_enabled(r)))
                .flatten()
                .copied()
                .collect(),
            ..self
        }
    }

    /// The same with options alone, all themed rules still on.
    #[cfg(test)]
    pub fn with_options(self, options: &'a Options) -> Context<'a> {
        Context { options, ..self }
    }

    /// The same for fixing a file, with the `options` and the rules to leave out from
    /// `Options::for_fixing`. Those have no fix, and neither have the others that go, which
    /// `fix` doesn't compare (`depends_on_the_rest`): they would be paid for in every lint.
    pub(crate) fn for_fixing<'b>(
        &'b self,
        (options, left_out): &'b (Options, Vec<&'static str>),
    ) -> Context<'b> {
        let on = |r: &Rule| {
            !self.is_off(r.name)
                && (r.fixable || !super::depends_on_the_rest(r.name))
                && !left_out.contains(&r.name)
        };
        Context {
            spec_base: Box::new(|name| (self.spec_base)(name)),
            gradle: self.gradle,
            themes: super::themes::On::new(on),
            options,
            unfixed: self.unfixed.clone(),
            left_out: left_out.clone(),
        }
    }

    /// Whether `rule` is one the config has off, and that is only worked out when it is on.
    pub(crate) fn is_off(&self, rule: &str) -> bool {
        self.themes.is_off(rule) || self.left_out.contains(&rule)
    }
}

use super::options::{self, Options};
use super::spock::Classes;

/// The project's cell for `root` in `cache`, made the first time.
fn cell<T>(cache: &PerRoot<T>, root: &Path) -> Arc<OnceLock<T>> {
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(root.to_path_buf())
        .or_default()
        .clone()
}

type Words = HashMap<Box<str>, Vec<(u32, u8)>>;

/// The maps an index's words are split over, so that they can be merged on every core.
const SHARDS: usize = 64;

/// The map of `SHARDS` that holds `word`: any spread will do.
fn shard(word: &[u8]) -> usize {
    let sum = |h: usize, &b: &u8| h.wrapping_mul(31).wrapping_add(usize::from(b));
    word.iter().fold(word.len(), sum) % SHARDS
}

#[derive(Default)]
struct Index {
    files: Vec<PathBuf>,
    /// For each word, the files it appears in (indexes into `files`, ascending) and the ways
    /// it appears there (`MEMBER`, `STRING`, ...). Each word is in the map `shard` gives.
    words: Vec<Words>,
    /// A cap was hit, so a name may be used in a file that wasn't scanned.
    capped: bool,
}

impl Projects {
    pub fn new(fixed: Option<Config>) -> Projects {
        Projects {
            fixed,
            cache: Mutex::default(),
            files: Mutex::default(),
            classes: Mutex::default(),
            known: Mutex::default(),
            gradle: Default::default(),
        }
    }

    /// Forget every index, for when files may have changed (the LSP, on save).
    pub fn clear(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.files.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.classes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.gradle.clear();
    }

    /// For SpockUnassertedCondition and the other Spock rules (see `spock::class`): whether
    /// the class named `name`, a superclass in the file at `path`, is a Spock spec, by the
    /// classes of the file's project. `Some(true)` when every declaration of it extends a
    /// spec, through any chain of the project's classes; `Some(false)` when every one ends
    /// at a class extending nothing; `None` (unknown) otherwise, as for a base from a
    /// library, two declarations that disagree, or no project.
    /// The Gradle rules read the wrapper and scripts around a build script through this
    /// `Projects`, so each is read once while it stays the same on disk.
    pub fn spec_base<'a>(&'a self, path: &'a Path) -> Context<'a> {
        let classes = OnceLock::new();
        let mut cx = Context::new(move |name: &str| {
            let classes = classes.get_or_init(|| {
                let file =
                    config::normalize(&std::env::current_dir().unwrap_or_default().join(path));
                let root = root_of(&file)?;
                let cell = cell(&self.classes, &root);
                cell.get_or_init(|| self.classes_of(&root));
                Some(cell)
            });
            let classes = classes.as_ref()?.get()?;
            super::spock::spec(&|name| classes.decls(name), name, &|_| None)
        });
        cx.gradle = Some(&self.gradle);
        cx
    }

    /// For `fix::fix`, which checks its edits against every rule without the project's
    /// Spock bases: this `Projects`' Gradle cache alone.
    pub fn gradle_context(&self) -> Context<'_> {
        let mut cx = Context::new(|_| None);
        cx.gradle = Some(&self.gradle);
        cx
    }

    /// The files of the project at `root` that a lint looks at, and whether there are too many.
    fn files_of(&self, root: &Path) -> Arc<OnceLock<(Vec<PathBuf>, bool)>> {
        let cell = cell(&self.files, root);
        cell.get_or_init(|| {
            let mut res = Resolver::new(self.fixed.clone(), None);
            let (mut files, mut bytes, mut capped) = (Vec::new(), 0, false);
            if let Ok(cfg) = res.inside(root) {
                walk(
                    root,
                    &cfg,
                    &mut res,
                    &mut files,
                    &mut bytes,
                    &mut capped,
                    CAPS,
                );
            }
            (files, capped)
        });
        cell
    }

    /// The classes of the project at `root`. A file that doesn't parse has none; past the
    /// walk's caps there are none at all.
    fn classes_of(&self, root: &Path) -> ProjectClasses {
        let cell = self.files_of(root);
        let mut all = ProjectClasses::default();
        let Some((files, false)) = cell.get() else {
            return all;
        };
        let known = || self.known.lock().unwrap_or_else(|e| e.into_inner());
        let before = known().get(root).cloned().unwrap_or_default();
        // the lint workers all wait for this, so it has every core
        let found = par_map(files, |f| {
            // before the read, so a change after it is seen the next time
            let mut now = stamp(f);
            if let Some((then, classes)) = before.get(f)
                && now.as_ref() == Some(then)
            {
                return Ok((now, classes.clone()));
            }
            let classes = match std::fs::read(f).map(String::from_utf8) {
                Ok(Ok(src)) => FileClasses::new(&src),
                Ok(Err(_)) => FileClasses::default(),
                // not kept, so it is tried again the next time
                Err(_) => {
                    now = None;
                    FileClasses::default()
                }
            };
            Ok((now, Arc::new(classes)))
        });
        // a file that made the scan panic: no classes, rather than an answer from some of them
        let Ok(found) = found.into_iter().collect::<Result<Vec<_>, _>>() else {
            return all;
        };
        // anew, without the files that are gone or that a config now excludes
        let mut kept = Known::new();
        for (i, (f, (stamp, its))) in files.iter().zip(found).enumerate() {
            for name in &its.names {
                all.named.entry(name.clone()).or_default().push(i);
            }
            if its.any {
                all.any.push(i);
            }
            if let Some(stamp) = stamp {
                kept.insert(f.clone(), (stamp, its.clone()));
            }
            all.files.push((f.clone(), its));
        }
        known().insert(root.to_path_buf(), Arc::new(kept));
        all
    }

    /// Drop the UnusedPrivateMethod and UnusedPrivateField reports in `vs` (of `src`, the
    /// text of the file at `path`) whose name another file of the project uses.
    pub fn filter(&self, path: &Path, src: &str, vs: &mut Vec<Violation>) {
        if !vs.iter().any(|v| RULES.contains(&v.rule)) {
            return;
        }
        let file = config::normalize(&std::env::current_dir().unwrap_or_default().join(path));
        let joined = is_joined_on_hubitat(src);
        // a Gradle build outside git and with no config is still one build (#237)
        let Some(root) = root_of(&file).or_else(|| {
            file.ancestors()
                .skip(1)
                .find(|d| {
                    ["settings.gradle", "settings.gradle.kts"]
                        .iter()
                        .any(|n| d.join(n).is_file())
                })
                .map(Path::to_path_buf)
        }) else {
            // the files it is joined with are not known
            vs.retain(|v| !(joined && v.owner.is_none() && RULES.contains(&v.rule)));
            return;
        };
        let cell = cell(&self.cache, &root);
        let idx = cell.get_or_init(|| {
            let files = self.files_of(&root);
            files.get().map(Index::build).unwrap_or_default()
        });
        let me = idx.position(&root, &file);
        vs.retain(|v| {
            let Some(name) = RULES
                .contains(&v.rule)
                .then(|| src.get(v.span.clone()))
                .flatten()
            else {
                return true;
            };
            let mut names = vec![name.to_string()];
            // `getFoo()` is also called as the property `foo`
            if v.rule == "UnusedPrivateMethod" {
                names.extend(property_names(name));
            }
            // a script's methods belong to the class named after the file
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let owner = v.owner.as_deref().unwrap_or(stem);
            // a field is read with a receiver or by name; a method also called bare
            let kinds = if v.rule == "UnusedPrivateField" {
                MEMBER | STRING
            } else {
                MEMBER | STRING | CALL
            };
            // a build script's own methods are the project's too: another build script calls
            // them as `rootProject.f()`, `project(':a').f()`, `parent.f()`, or bare from a
            // subproject, which inherits its parents' methods (#237); after `println`, a bare
            // call scans as `BARE`
            let build_script = v.owner.is_none()
                && v.rule == "UnusedPrivateMethod"
                && file.extension().is_some_and(|e| e == "gradle");
            !idx.capped
                && !names.iter().any(|n| {
                    idx.used_elsewhere(n, kinds, owner, me)
                        || (build_script && idx.used_in_build_script(n, kinds | BARE, me))
                        || (joined && v.owner.is_none() && idx.used_in_another(n, me))
                })
        });
    }
}

/// For navigation in the language server.
impl Projects {
    /// The files that define the shared library step `name` for the file at `path`: the one in
    /// the nearest `vars` directory beside or above it, else every one in the project. `open`
    /// are files that count as there whether or not they are on disk. None if the nearest one is
    /// a link out of the project. An error if the project is too large to search.
    pub fn step_files(
        &self,
        path: &Path,
        name: &str,
        open: &[&Path],
    ) -> Result<Vec<PathBuf>, String> {
        let file = config::normalize(&std::env::current_dir().unwrap_or_default().join(path));
        let Some(root) = root_of(&file) else {
            return Ok(Vec::new());
        };
        let script = format!("{name}.groovy");
        for d in file
            .ancestors()
            .skip(1)
            .take_while(|d| d.starts_with(&root))
        {
            let f = d.join("vars").join(&script);
            // by listing the directory, since `is_file` takes a name in another case on macOS
            // and Windows
            let listed = || {
                let entries = std::fs::read_dir(d.join("vars")).into_iter().flatten();
                entries.flatten().any(|e| e.file_name() == *script) && f.is_file()
            };
            if open.contains(&&*f) {
                return Ok(vec![f]);
            }
            if listed() {
                // no answer, rather than another file of that name
                return Ok(Vec::from_iter(under(&root, &f).then_some(f)));
            }
        }
        let cell = self.files_of(&root);
        let Some((files, false)) = cell.get() else {
            return Err(format!(
                "{} is too large to search for steps",
                root.display()
            ));
        };
        let mut found: Vec<PathBuf> = files
            .iter()
            .map(PathBuf::as_path)
            .chain(open.iter().copied().filter(|f| f.starts_with(&root)))
            .filter(|f| f.file_name().is_some_and(|n| n == &*script))
            .filter(|f| super::jenkins::library_step(f))
            .map(Path::to_path_buf)
            .collect();
        found.sort();
        found.dedup();
        Ok(found)
    }

    /// The files of the project of the file at `path`, in order, with the `open` ones of it. An
    /// error if it is too large to search.
    pub fn files(&self, path: &Path, open: &[&Path]) -> Result<Vec<PathBuf>, String> {
        let file = config::normalize(&std::env::current_dir().unwrap_or_default().join(path));
        let Some(root) = root_of(&file) else {
            return Ok(Vec::new());
        };
        let cell = self.files_of(&root);
        let Some((files, false)) = cell.get() else {
            return Err(format!("{} is too large to search", root.display()));
        };
        let mut all = files.clone();
        let open = open.iter().filter(|f| f.starts_with(&root));
        all.extend(open.map(|f| f.to_path_buf()));
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// Whether `file` is in the project of the file `from`, as `under` judges it.
pub(crate) fn in_project(from: &Path, file: &Path) -> bool {
    let from = config::normalize(&std::env::current_dir().unwrap_or_default().join(from));
    root_of(&from).is_some_and(|root| under(&root, file))
}

/// Whether `file` is under `root` once links are followed, its directories' included: a pull
/// request can commit a link, and an editor must not show text from outside the repository.
/// `root` is that of the calling file: a linked directory may hold a `.git` or a config, which
/// would make it the root of the files in it. The walk needs no such check, as it follows no
/// links.
fn under(root: &Path, file: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    real(root).is_some_and(|root| real(file).is_some_and(|f| f.starts_with(root)))
}

/// The nearest directory above `file` holding `.git` or a config file.
fn root_of(file: &Path) -> Option<PathBuf> {
    file.ancestors().skip(1).find_map(|d| {
        (d.join(".git").exists() || config::FILE_NAMES.iter().any(|n| d.join(n).is_file()))
            .then(|| d.to_path_buf())
    })
}

impl Index {
    fn build((files, capped): &(Vec<PathBuf>, bool)) -> Index {
        let mut idx = Index {
            capped: *capped,
            ..Index::default()
        };
        if idx.capped {
            return idx;
        }
        let shards = || -> Vec<Words> { (0..SHARDS).map(|_| Words::new()).collect() };
        // Each worker's words, over all the files it took: it takes them in order, so a word's
        // files are ascending, and the last one is the file at hand or an earlier one.
        let parts = par_fold(files.len(), shards, |words, i| {
            let at = u32::try_from(i).unwrap_or(u32::MAX - 1);
            // a file that went away or can't be read uses nothing
            let src = std::fs::read(&files[i]).unwrap_or_default();
            scan(&src, |w, kind| {
                let map = &mut words[shard(w)];
                let Ok(w) = std::str::from_utf8(w) else {
                    return;
                };
                match map.get_mut(w) {
                    Some(files) => match files.last_mut() {
                        Some((f, k)) if *f == at => *k |= kind,
                        _ => files.push((at, kind)),
                    },
                    None => {
                        map.insert(w.into(), vec![(at, kind)]);
                    }
                }
            });
        });
        // a file that made the scan panic may use any name, as past a cap
        let Some(parts) = parts.into_iter().collect::<Option<Vec<_>>>() else {
            idx.capped = true;
            return idx;
        };
        // the workers' maps of one shard, merged by whichever worker takes it
        let mut by_shard: Vec<Vec<Words>> = (0..SHARDS).map(|_| Vec::new()).collect();
        for part in parts {
            for (all, words) in by_shard.iter_mut().zip(part) {
                all.push(words);
            }
        }
        let by_shard: Vec<_> = by_shard.into_iter().map(Mutex::new).collect();
        let merged = par_fold(SHARDS, Vec::new, |done, i| {
            let mut maps =
                std::mem::take(&mut *by_shard[i].lock().unwrap_or_else(|e| e.into_inner()));
            maps.sort_unstable_by_key(HashMap::len);
            let mut all = maps.pop().unwrap_or_default();
            for (w, files) in maps.into_iter().flatten() {
                all.entry(w).or_default().extend(files);
            }
            for files in all.values_mut() {
                files.sort_unstable();
            }
            done.push((i, all));
        });
        idx.words = shards();
        for part in merged {
            idx.capped |= part.is_none();
            for (i, words) in part.into_iter().flatten() {
                idx.words[i] = words;
            }
        }
        idx.files = files.clone();
        idx
    }

    /// The files `word` appears in, and how.
    fn uses(&self, word: &str) -> &[(u32, u8)] {
        self.words
            .get(shard(word.as_bytes()))
            .and_then(|words| words.get(word))
            .map_or(&[], Vec::as_slice)
    }

    /// `file`'s index in `files`, also when it was named through a symlink.
    fn position(&self, root: &Path, file: &Path) -> Option<u32> {
        let at = |f: &Path| self.files.iter().position(|p| p == f);
        let found = at(file).or_else(|| {
            let real = std::fs::canonicalize(file).ok()?;
            at(&root.join(real.strip_prefix(std::fs::canonicalize(root).ok()?).ok()?))
        });
        found.and_then(|i| u32::try_from(i).ok())
    }

    /// Whether `name` appears in one of the ways in `kinds` in a file other than `me` that
    /// names `owner`, the type declaring it (or its bean name, `fooService` for
    /// `FooService`). Not in a file that declares a type of that name itself: a copy of the
    /// class, or one of the same name in another package.
    fn used_elsewhere(&self, name: &str, kinds: u8, owner: &str, me: Option<u32>) -> bool {
        let (a, b) = (self.uses(owner), self.uses(&lcfirst(owner)));
        let names_owner = |f: u32| {
            [a, b].iter().any(|ps| {
                ps.binary_search_by_key(&f, |x| x.0)
                    .is_ok_and(|i| ps[i].1 & DECL == 0)
            })
        };
        self.uses(name)
            .iter()
            .any(|&(f, k)| k & kinds != 0 && Some(f) != me && names_owner(f))
    }

    /// Whether `name` appears in any way in a file other than `me`.
    fn used_in_another(&self, name: &str, me: Option<u32>) -> bool {
        self.uses(name).iter().any(|&(f, _)| Some(f) != me)
    }

    /// Whether `name` appears in one of the ways in `kinds` in a `.gradle` script other
    /// than `me`, whatever it names.
    fn used_in_build_script(&self, name: &str, kinds: u8, me: Option<u32>) -> bool {
        self.uses(name).iter().any(|&(f, k)| {
            k & kinds != 0
                && Some(f) != me
                && self
                    .files
                    .get(f as usize)
                    .is_some_and(|p| p.extension().is_some_and(|e| e == "gradle"))
        })
    }
}

/// Whether Hubitat makes one script of this file and others: an app or driver that has
/// `#include ns.Library`, or such a library, which starts with `library(name: .., namespace: ..)`.
/// Its private members can be used in each of the others.
fn is_joined_on_hubitat(src: &str) -> bool {
    let library = |l: &str| {
        l.strip_prefix("library")
            .is_some_and(|rest| rest.trim_start().starts_with('('))
    };
    src.lines().any(|l| l.starts_with("#include "))
        || (src.contains("namespace") && src.lines().any(library))
}

/// The Groovy files under `dir` as a directory walk takes them: never through a symlink,
/// not in skipped or excluded directories, and only regular files. `cfg` governs `dir`,
/// unless it has a config of its own.
fn walk(
    dir: &Path,
    cfg: &Arc<Config>,
    res: &mut Resolver,
    out: &mut Vec<PathBuf>,
    bytes: &mut u64,
    capped: &mut bool,
    (max_files, max_bytes): (usize, u64),
) {
    let Ok(entries) = entries(dir) else {
        return;
    };
    let Ok(cfg) = governing(&entries, dir, cfg, res) else {
        // a config that can't be read: nothing below it is linted either
        return;
    };
    for (p, kind) in entries {
        if *capped {
            return;
        }
        if kind.is_dir() {
            if !crate::is_skipped_dir(&p) && !cfg.excluded(&p) {
                walk(&p, &cfg, res, out, bytes, capped, (max_files, max_bytes));
            }
        } else if kind.is_file() && crate::is_walked_file(&p) && !cfg.excluded(&p) {
            let Ok(len) = std::fs::symlink_metadata(&p).map(|m| m.len()) else {
                continue;
            };
            *bytes += len;
            out.push(p);
            *capped = out.len() > max_files || *bytes > max_bytes || len > crate::MAX_FILE_BYTES;
        }
    }
}

/// Calls `f` with each word of `src` outside comments and how it appears. In a string, an
/// interpolated name (`"$name"`, `"${a.name}"`) counts as code and a string that is one
/// word as `STRING`; other words in strings are prose and skipped. Slashy strings read as
/// code.
fn scan(src: &[u8], mut f: impl FnMut(&[u8], u8)) {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    let (n, mut i) = (src.len(), 0);
    // the closing quote of the string we are in, empty in code
    let mut close: &[u8] = b"";
    // the word before, when it was a bare one in code
    let mut prev: &[u8] = b"";
    while i < n {
        let c = src[i];
        let rest = &src[i..];
        if close.is_empty() {
            if rest.starts_with(b"//") {
                i += rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with(b"/*") {
                i += rest[2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(rest.len(), |k| k + 4);
                continue;
            }
            if c == b'\'' || c == b'"' {
                close = [&b"'''"[..], b"\"\"\"", b"'", b"\""]
                    .into_iter()
                    .find(|q| rest.starts_with(q))
                    .unwrap_or(b"'");
                i += close.len();
                continue;
            }
        } else if c == b'\\' {
            i += 2;
            continue;
        } else if rest.starts_with(close) {
            i += close.len();
            close = b"";
            continue;
        } else if c == b'\n' && close.len() == 1 {
            // a one-line string can't span lines; whatever this was, it ended
            close = b"";
        }
        if !word(c) {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && word(src[i]) {
            i += 1;
        }
        if c.is_ascii_digit() {
            continue;
        }
        let before = src[..start].trim_ascii_end();
        let before = before
            .strip_suffix(b"&")
            .or_else(|| before.strip_suffix(b"@"))
            .unwrap_or(before);
        let after = src[i..].iter().find(|&&b| b != b' ' && b != b'\t');
        // `foo(` and `foo {`, but not `void foo(`, which declares it
        let called = matches!(after, Some(b'(' | b'{'))
            && (!before.last().is_some_and(|&b| word(b))
                || matches!(
                    prev,
                    b"return" | b"assert" | b"throw" | b"else" | b"in" | b"case"
                ));
        // `"$name"` and `"${name}"` are code, a variable more often than a member
        let interpolated = before.ends_with(b"$") || before.ends_with(b"${");
        let quote = |b: Option<&u8>| matches!(b, Some(b'\'' | b'"'));
        let kind = if before.ends_with(b".") || before.ends_with(b"::") {
            MEMBER
        } else if !close.is_empty() && !interpolated {
            // a name used by name is the whole string (`'name'`); other words are prose
            if !(quote(src.get(start.wrapping_sub(1))) && quote(src.get(i))) {
                continue;
            }
            STRING
        } else if matches!(
            prev,
            b"class" | b"interface" | b"trait" | b"enum" | b"record"
        ) {
            DECL
        } else if called && close.is_empty() {
            CALL
        } else {
            BARE
        };
        prev = if kind == BARE { &src[start..i] } else { b"" };
        f(&src[start..i], kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_stops_past_either_cap() {
        let root = std::env::temp_dir().join(format!("groovyfmt-caps-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for f in ["A.groovy", "B.groovy", "sub/C.groovy"] {
            std::fs::write(root.join(f), "x = 1\n").unwrap();
        }
        let walked = |caps| {
            let (mut files, mut bytes, mut capped) = (Vec::new(), 0, false);
            let mut res = Resolver::new(None, None);
            walk(
                &root,
                &Arc::default(),
                &mut res,
                &mut files,
                &mut bytes,
                &mut capped,
                caps,
            );
            (files.len(), capped)
        };
        // 3 files of 6 bytes: at a cap is within it
        assert_eq!(walked((3, 18)), (3, false));
        assert_eq!(walked((2, 18)), (3, true));
        assert_eq!(walked((3, 17)), (3, true));
        assert_eq!(walked((1, 18)), (2, true));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_files_class_names_are_found_without_parsing_it() {
        let names = |src: &str| {
            let found = FileClasses::new(src);
            (found.names.join(" "), found.any)
        };
        let is = |n: &str| (n.to_string(), false);
        assert_eq!(
            names("class A { }\nabstract class B<T> extends A { }"),
            is("A B")
        );
        assert_eq!(
            names("class\n  A{}\nclass \\\n B {}\nclass\u{feff} C\u{a0}{}"),
            is("A B C")
        );
        assert_eq!(names("class Caf\u{e9}$1_x{}"), is("Caf\u{e9}$1_x"));
        // not a declaration, but no harm: the tree decides
        assert_eq!(names("// a class of its own"), is("of"));
        assert_eq!(
            names("x.class\n(y)\nclasses = 1\nsubclass()\nclass"),
            is("")
        );
        assert_eq!(names("class /* c */ A { }"), (String::new(), true));
        assert_eq!(names("class// c\nA { }"), (String::new(), true));
    }

    #[test]
    fn only_files_that_may_declare_the_class_are_parsed() {
        let root = std::env::temp_dir().join(format!("groovyfmt-lazy-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, src) in [
            ("A.groovy", "class A extends B { }\n"),
            ("B.groovy", "class /* c */ B extends Specification { }\n"),
            ("C.groovy", "class C extends A { }\n"),
            // two of one name that disagree, and one that doesn't parse
            ("D.groovy", "class D extends A { }\n"),
            ("D2.groovy", "class D { }\n"),
            ("E.groovy", "class D extends A { \n"),
        ] {
            std::fs::write(root.join(name), src).unwrap();
        }
        let projects = Projects::new(None);
        let classes = projects.classes_of(&root);
        let spec = |name: &str| super::super::spock::spec(&|n| classes.decls(n), name, &|_| None);
        let parsed = || -> Vec<_> {
            let done = classes
                .files
                .iter()
                .filter(|(_, c)| c.parsed.get().is_some());
            done.map(|(f, _)| f.file_stem().unwrap().to_str().unwrap())
                .collect()
        };
        assert_eq!(parsed(), Vec::<&str>::new());
        assert_eq!(spec("A"), Some(true));
        assert_eq!(parsed(), ["A", "B"]);
        assert_eq!(spec("D"), None);
        assert_eq!(classes.decls("D").unwrap().len(), 2);
        assert_eq!(spec("Gone"), None);
        assert_eq!(parsed(), ["A", "B", "D", "D2", "E"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn after_a_clear_only_changed_files_are_parsed_again() {
        let root = std::env::temp_dir().join(format!("groovyfmt-parsed-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let write = |name: &str, src: &str| std::fs::write(root.join(name), src).unwrap();
        write("A.groovy", "class A extends B { }\n");
        write("B.groovy", "class B extends Specification { }\n");
        write("C.groovy", "class C { }\n");
        let projects = Projects::new(None);
        let spec = |name: &str| {
            let classes = projects.classes_of(&root);
            super::super::spock::spec(&|name| classes.decls(name), name, &|_| None)
        };
        let kept = |name: &str| {
            projects.known.lock().unwrap()[&root][&root.join(name)]
                .1
                .clone()
        };
        assert_eq!(spec("A"), Some(true));
        let (a, b) = (kept("A.groovy"), kept("B.groovy"));
        projects.clear();
        write(
            "B.groovy",
            "class B extends Object2 { }\nclass Object2 { }\n",
        );
        std::fs::remove_file(root.join("C.groovy")).unwrap();
        assert_eq!(spec("A"), Some(false), "the change is seen");
        assert!(Arc::ptr_eq(&a, &kept("A.groovy")), "A was not parsed again");
        assert!(!Arc::ptr_eq(&b, &kept("B.groovy")));
        assert_eq!(
            projects.known.lock().unwrap()[&root].len(),
            2,
            "C is forgotten"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_class_scan_runs_only_for_the_spock_rules() {
        // #316: with every Spock rule off the project was still scanned
        let root = std::env::temp_dir().join(format!("groovyfmt-spock-off-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(
            root.join("Base.groovy"),
            "class Base extends Specification { }\n",
        )
        .unwrap();
        let file = root.join("A.groovy");
        let src = "class A extends Base {\n  def f() {\n    then:\n    if (x) { y == 1 }\n  }\n}\n";
        let off: String = super::super::spock::RULES
            .iter()
            .map(|r| format!("{} = false\n", r.name))
            .collect();
        let scanned = |config: &str| {
            let projects = Projects::new(None);
            let cfg = Config::parse(config).unwrap();
            let vs = super::super::run(&file, &file, src, &cfg, &projects).unwrap();
            let n = projects.classes.lock().unwrap().len();
            (n, vs.iter().any(|v| v.rule.starts_with("Spock")))
        };
        assert_eq!(scanned(""), (1, true));
        assert_eq!(scanned(&format!("[lint]\n{off}")), (0, false));
        // which judges `groovyfmt-ignore SpockUnassertedCondition` with the rule off
        let config = format!("[lint]\nUnusedSuppression = true\n{off}");
        assert_eq!(scanned(&config), (1, false));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
