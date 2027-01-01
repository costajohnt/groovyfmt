#!/usr/bin/env python3
"""Compare groovyfmt with npm-groovy-lint on public projects that configure npm-groovy-lint.

docs/comparison.md holds the results: the text of scripts/comparison-page.md with the numbers from here in it.
Run it with a newer groovyfmt to bring them up to date:

    python3 -I scripts/compare-npm-groovy-lint.py --work DIR --groovyfmt BIN --ngl NODE_MODULES --java JAVA STEP...

STEP is one or more of:
  fetch    get each project at its commit into DIR/repos
  ngl      lint each with npm-groovy-lint, into DIR/out
  gf       lint each with groovyfmt, into DIR/out
  compare  match the two by file, line and rule, and sort the differences into groups
  layout   count the reports on layout that groovyfmt --check has, as --lint leaves them out
  fix      run the fixes of each on copies, twice, into DIR/fixed, and lint the results with
           npm-groovy-lint
  fixed    parse the results with Groovy 3 and 4 and count what the fixes did
  cases    run the fixes of each on the files in scripts/comparison-cases, each a few lines that
           show one kind of result, and parse what comes out
  time     time both, npm-groovy-lint without its server and with it running
  page     write docs/comparison.md from what the other steps found

fixed and cases need --groovy, a directory with groovy-3*.jar and groovy-4*.jar.

NODE_MODULES holds npm-groovy-lint (npm install --ignore-scripts npm-groovy-lint@19.0.3). It,
JAVA and BIN have to be inside DIR.

Adding a project means running someone else's code through a compiler: CodeNarc and
npm-groovy-lint compile the files they read. What follows are safeguards, not a guarantee.
Before each run `check` refuses a checkout with ASTTest in it (that annotation runs code while it
compiles), a source in another encoding, a link that leaves it, and any configuration but a plain
.groovylintrc.json that extends npm-groovy-lint's own. @Grab is switched off. The run has no
network, no home directory and no capabilities, and can only write to an empty directory of its
own (Linux, `unshare` and `setpriv`).
"""
import argparse, collections, difflib, json, os, re, shutil, stat, subprocess, sys, time, zipfile

# repository, commit, the directory to lint ("." is the root), the configuration if it isn't in it
PROJECTS = [l.split() for l in '''
opensearch-project/opensearch-build-libraries 9f6449b854c1623d4538fdf4a43802798f6bb832 .
folio-org/pipelines-shared-library 3bc50f40461088e7a364efed5f2439011b18cdb1 .
DontShaveTheYak/jenkins-std-lib c9049318b8fafaee3db3151add11e42b5a0a7b21 .
mschuchard/jenkins-devops-libs bb831d3f133c1858c382d686254f09ed1aad996a .
aboe026/jenkins-shared-library a9f0b5f07598d9053d0e00cb37917f8cfe69d213 .
Percona-Lab/jenkins-pipelines d9628d9969a8c97e9eede79af7b474090e1ca6e1 .
opencord/ci-management 2888211b0385d4f336a4982a989e84146b24ff52 .
adoptium/ci-jenkins-pipelines 975164479dd8b377d7a2f084d28fee77e3acc7fe . .github/linters/.groovylintrc.json
csramanareddy/jenkins-pipeline-scripts 301e47f5ba3c1df3d8369e52c47b44e53fe80e5d .
couchbase/sync_gateway 2a85702677f7017a4703daf41e8775d2ce66cee5 .
nextflow-io/nf-schema c3986dfbf08ca076f1d27b20cd829f67edcce001 .
quiltdata/nf-quilt f77d10e6ee2a683d0d7899522a2b1e1da289e41a .
nf-neuro/nf-bids 57e4e3134e770075ab276cf2d4e356aaa44ac43c .
bio-raum/gabi 5725f977e2356d279fd5593ede680a90a5575c7d .
JPTeamIOR/nf-PCAProfiler f0db6b23cd2ad330a3d774c81ff1d1858bc494b8 .
CodeNarc/CodeNarc 3798c50332d1cceb237462dec79d52f9dfdb6f5f .
openlibraryenvironment/mod-rs 6547cfef2139e6b3de2b16b00f3376afeb965402 .
MauroDataMapper/mauro-micronaut 3a67c631e9510851e1564ab1b170b65e0499c107 .
crazyrokr/callis-java 745299bafa21241ae42b4c76f97a9b0239aa5dc8 .
platiagro/tests 488b5ef16e48451792bd3ca7ef3f6c5f53a9fc45 cucumber-geb
ljbotero/hubitat-flair-vents a2287cbf2c2bbf52e2b846f60d1679befdd6eed8 .
syepes/Hubitat 72e8d3ef67e3920336bd4030bcec4dc0826f1b64 .
Nomi-CEu/Nomi-CEu 6da8a432bb2c9a4186de94198d07b5b15c461d64 overrides/groovy
TerryEbdon/WebDoxy 256dfd9c3d8fa437570a084c2dabf1f2341f1fe3 .
chrisred/logicmonitor-zerto 11f0ebe3b62c53ef2f216e940e5ecf51735c1f54 .
LFDT-Paladin/paladin 67b3c0cf35193a4baa56995d4d843f531d35beb9 .
ericmaino/gradle-lifecycle 1b839ad5ceff894c78225ca81e4f4684294ac118 .
'''.strip().splitlines()]

# npm-groovy-lint's defaults: **/*.groovy, **/*.gvy, **/Jenkinsfile, **/*.gradle, **/*.nf
NGL_FILES = re.compile(r'(?:\.(?:groovy|gvy|gradle|nf)|^Jenkinsfile)$')
# directories and files Ant leaves out by default
ANT_SKIPS = {'.git', '.svn', '.hg', '.bzr', 'CVS', 'SCCS'}


class Refused(Exception):
    pass


def read(path):
    with open(path, 'rb') as f:
        return f.read()


def check_source(name, data):
    """Refuse a file with ASTTest in it: Groovy runs the closure of @ASTTest while it compiles.
    The name can be written with \\uXXXX escapes, and after `@` and a space."""
    if NGL_FILES.search(os.path.basename(name)) and (b'\0' in data or data.startswith((b'\xff\xfe', b'\xfe\xff'))):
        raise Refused(f'{name} is not UTF-8, which is all that is searched')
    s = data.decode('utf-8', 'replace')
    if 'ASTTest' in s or 'ASTTest' in re.sub(r'\\u+([0-9a-fA-F]{4})', lambda m: chr(int(m[1], 16)), s):
        raise Refused(f'{name} has ASTTest, which runs code while it compiles')


def check_config(root, path, own):
    """Refuse a configuration that is not a plain JSON file of the checkout, or that loads another
    file. `own`: the directory of npm-groovy-lint's configurations, the only ones to extend."""
    if not re.fullmatch(r'\.groovylintrc(-[a-z-]+)?\.json', os.path.basename(path)) or os.path.islink(path) or not os.path.isfile(path):
        raise Refused(f'{path} is not a .groovylintrc.json')
    if not os.path.realpath(path).startswith(os.path.realpath(root) + os.sep):
        raise Refused(f'{path} is outside the checkout')
    strings_or_comments = r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*.*?\*/'
    c = json.loads(re.sub(strings_or_comments, lambda m: m[0] if m[0][0] == '"' else '', read(path).decode(), flags=re.S))
    # codenarcRulesets names rule set files, and a Groovy one is a program
    extra = set(c) - {'extends', 'rules', 'see-also'}
    if extra:
        raise Refused(f'{path} has {", ".join(sorted(extra))}')
    e = c.get('extends', [])
    for x in [e] if isinstance(e, str) else e:
        if not re.fullmatch('[a-z-]+', x) or not os.path.isfile(f'{own}/.groovylintrc-{x}.json'):
            raise Refused(f'{path} extends {x}')
    # a rule can also be named by a class; only CodeNarc's rule names are let through
    for r in c.get('rules', {}):
        if not re.fullmatch(r'(\w+\.)?[A-Z]\w*', r):
            raise Refused(f'{path} has the rule {r}')


def check_tree(root):
    for b, ds, fs in os.walk(root):
        if '.git' in ds and b == root:
            ds.remove('.git')
        for f in ds + fs:
            if os.path.islink(f'{b}/{f}') and not (os.path.realpath(f'{b}/{f}') + os.sep).startswith(os.path.realpath(root) + os.sep):
                raise Refused(f'{b}/{f} is a link that leaves the checkout')
        for f in fs:
            if os.path.isfile(f'{b}/{f}'):
                check_source(f'{b}/{f}', read(f'{b}/{f}'))


def copy(a, b, like=None):
    """The regular files of the tree at `a` as `b`, without its history and without links. With
    `like`, only those that are in that tree too, for one that comes from the sandbox: what ran
    there may have left anything."""
    if not stat.S_ISDIR(os.lstat(a).st_mode):
        raise Refused(f'{a} is not a directory')
    shutil.rmtree(b, ignore_errors=True)
    os.makedirs(b)
    for d, ds, fs in os.walk(a):  # doesn't enter linked directories
        sub = os.path.relpath(d, a)
        if d == a and '.git' in ds:
            ds.remove('.git')
        for f in fs:
            if not stat.S_ISREG(os.lstat(f'{d}/{f}').st_mode) or like and not is_file(like, sub, f):
                continue
            os.makedirs(f'{b}/{sub}', exist_ok=True)
            with os.fdopen(os.open(f'{d}/{f}', os.O_RDONLY | os.O_NOFOLLOW), 'rb') as r, open(f'{b}/{sub}/{f}', 'wb') as w:
                shutil.copyfileobj(r, w)


def is_file(root, sub, f):
    """Whether root/sub/f is a regular file, and no part of the way there from `root` is a link."""
    at = root
    for part in os.path.normpath(f'{sub}/{f}').split(os.sep):
        at = f'{at}/{part}'
        if not os.path.lexists(at) or os.path.islink(at):
            return False
    return os.path.isfile(at)


if __name__ != '__main__':
    raise SystemExit
ap = argparse.ArgumentParser()
ap.add_argument('--work', required=True)
ap.add_argument('--groovyfmt')
ap.add_argument('--ngl')
ap.add_argument('--java')
ap.add_argument('--groovy')
ap.add_argument('--commit', help='the commit of groovyfmt, for the page, if it is not a release')
ap.add_argument('--release', help='the version of groovyfmt, for the page, if a release candidate still has the one before')
ap.add_argument('--keep', action='store_true', help='fix: keep what the fixes of npm-groovy-lint made in an earlier run')
ap.add_argument('--only', default='', help='only projects whose name contains this')
ap.add_argument('steps', nargs='+')
A = ap.parse_args()
W = os.path.realpath(A.work)
if os.geteuid() == 0:
    sys.exit('not as root: the sandbox is made for a user with few rights')


def tool(x, below=True):
    """The full path of a program or directory, settled before any project is touched."""
    x = os.path.realpath(x) if x else sys.exit('--groovyfmt, --ngl and --java are needed')
    return x if os.path.exists(x) and (not below or x.startswith(W + os.sep)) else sys.exit(f'{x} is missing, or not inside --work')


NODE = tool(shutil.which('node') or '/usr/bin/node', below=False)
A.groovyfmt, A.ngl, A.java = tool(A.groovyfmt), tool(A.ngl), tool(A.java)
A.groovy = A.groovy and tool(A.groovy)
P = [p for p in PROJECTS if A.only in p[0]]
JAVA_OPTIONS = '-Xms256m,-Xmx2g,-Dgroovy.grape.enable=false'


def name(p):
    return p[0].replace('/', '__')


def out(p, what):
    return f'{W}/out/{name(p)}.{what}.json'


def where(p, base='repos'):
    return os.path.normpath(f'{W}/{base}/{name(p)}/{p[2]}')


def config(p):
    return f'{W}/repos/{name(p)}/{p[3]}' if len(p) > 3 else where(p) + '/.groovylintrc.json'


def check(p):
    """Refuse a checkout that could run code, and move it to where no step looks."""
    root = f'{W}/repos/{name(p)}'
    try:
        check_config(root, config(p), f'{A.ngl}/npm-groovy-lint/lib')
        check_tree(root)
    except (Refused, ValueError, OSError) as e:
        os.makedirs(f'{W}/refused', exist_ok=True)
        os.rename(root, f'{W}/refused/{name(p)}-{int(time.time())}')
        sys.exit(f'refused, and moved to {W}/refused: {e}')


def save(step, r):
    json.dump(r, open(f'{W}/out/sum-{step}.json', 'w'), indent=1)


def saved(step):
    return json.load(open(f'{W}/out/sum-{step}.json'))


# DIR read only but for one directory, and no network, home directory, other process, variable or
# capability, so that the mounts can't be undone
SANDBOX = '''set -e
mount --bind "$1" /mnt
for d in /home /root /tmp /run /var/tmp /dev/shm; do mount -t tmpfs none $d; done
mkdir -p "$1" /tmp/home
mount --bind /mnt "$1"
mount -o remount,ro,bind "$1"
mount --bind "/mnt/$2" "$1/$2"
umount -l /mnt
mount -o remount,ro,bind /
ip link set lo up
cd "$3"
shift 3
exec setpriv --bounding-set=-all --inh-caps=-all --no-new-privs env -i PATH=/usr/bin:/bin HOME=/tmp/home LANG=C.UTF-8 "$@"
'''


def sandboxed(cwd, command, result, source=None):
    """Run `command` in `cwd` with an empty directory W/run to write to, and copy the file it leaves
    there under the name of `result` to `result`, if it is a regular one. With `source`, a copy of it is in W/run/src."""
    run = f'{W}/run'
    shutil.rmtree(run, ignore_errors=True)
    os.mkdir(run)
    if source:
        copy(source, run + '/src')
    r = subprocess.run(['unshare', '-rnmpf', '--kill-child', '--mount-proc', 'bash', '-c', SANDBOX, 'sandbox', W, 'run', cwd, *command],
                       capture_output=True, text=True, stdin=subprocess.DEVNULL, start_new_session=True)
    made = f'{run}/{os.path.basename(result)}'
    if os.path.lexists(made) and stat.S_ISREG(os.lstat(made).st_mode):
        shutil.copyfile(made, result, follow_symlinks=False)
    return r


def ngl_args(p):
    return [NODE, f'{A.ngl}/npm-groovy-lint/lib/index.js', '--javaexecutable', A.java, '--javaoptions=' + JAVA_OPTIONS, '--config', config(p)]


def gf_args(p):
    return [A.groovyfmt] + (['--config', f'{W}/repos/{name(p)}/{p[3]}'] if len(p) > 3 else [])


def fetch(p):
    d = f'{W}/repos/{name(p)}'
    if not os.path.isdir(d + '/.git'):
        env = dict(os.environ, GIT_LFS_SKIP_SMUDGE='1', GIT_TERMINAL_PROMPT='0')
        g = lambda *a: subprocess.run(['git', '-c', 'core.hooksPath=/dev/null', '-C', d, *a], check=True, env=env)
        os.makedirs(d)
        g('init', '-q')
        g('fetch', '-q', '--depth', '1', 'https://github.com/' + p[0], p[1])
        g('checkout', '-q', 'FETCH_HEAD')
    check(p)


def ngl_files(d):
    r = []
    for b, ds, fs in os.walk(d):
        ds[:] = [x for x in ds if x not in ANT_SKIPS]
        r += [os.path.relpath(f'{b}/{f}', d) for f in fs if NGL_FILES.search(f) and os.path.isfile(f'{b}/{f}')]
    return sorted(r)


def ngl(p):
    d, o = where(p), out(p, 'ngl')
    if os.path.exists(o):
        os.remove(o)
    check(p)
    t = time.monotonic()
    r = sandboxed(d, [*ngl_args(p), '--noserver', '--failon', 'none', '--output', f'{W}/run/{os.path.basename(o)}'], o)
    s = json.load(open(o))['summary'] if os.path.exists(o) else {}
    n = len(ngl_files(d))
    print(f'{p[0]}: ngl exit {r.returncode}, {time.monotonic() - t:.1f} s, {s.get("totalFilesLinted")} files (expected {n}), {s.get("totalFoundNumber")} reports', flush=True)
    if r.returncode or not s:
        print(re.sub(r'\x1b\[[0-9;]*m', '', r.stdout + r.stderr)[-1500:])


def gf(p):
    d = where(p)
    t = time.monotonic()
    r = subprocess.run([*gf_args(p), '--lint', '--output-format', 'json'], cwd=d, capture_output=True, text=True)
    open(out(p, 'gf'), 'w').write(r.stdout)
    s = json.loads(r.stdout)['summary'] if r.stdout else {}
    print(f'{p[0]}: groovyfmt exit {r.returncode}, {time.monotonic() - t:.2f} s, {s}\n   {r.stderr.strip()[:300]}', flush=True)
    # the files only npm-groovy-lint picks, so that their reports can be compared too
    have = {os.path.normpath(f['path']) for f in json.loads(r.stdout)['files']} if r.stdout else set()
    extra = [f for f in ngl_files(d) if f not in have]
    x = subprocess.run([*gf_args(p), '--lint', '--force', '--output-format', 'json', '--', *extra], cwd=d, capture_output=True, text=True).stdout if extra else ''
    open(out(p, 'gfx'), 'w').write(x)
    if extra:
        print(f'   {len(extra)} files only npm-groovy-lint picks')


# Rules of CodeNarc that groovyfmt's formatter covers: running it is the fix, so lint has no rule
FORMATTER = set("""Indentation TrailingWhitespace ConsecutiveBlankLines FileEndsWithoutNewline SpaceAfterCatch
SpaceAfterClosingBrace SpaceAfterComma SpaceAfterFor SpaceAfterIf SpaceAfterMethodCallName
SpaceAfterMethodDeclarationName SpaceAfterNotOperator SpaceAfterOpeningBrace SpaceAfterSemicolon SpaceAfterSwitch
SpaceAfterWhile SpaceAroundClosureArrow SpaceAroundMapEntryColon SpaceAroundOperator SpaceBeforeClosingBrace
SpaceBeforeOpeningBrace SpaceInsideParentheses""".split())


def gf_rules():
    return set(re.findall(r'(?m)^(?:on|off)\s+(\w+)', subprocess.run([A.groovyfmt, '--rules', '--config', '/dev/null'], capture_output=True, text=True).stdout))


# CodeNarc's rules that groovyfmt has nothing for, and why
NO_RULE = {
    'need the compiled classes of the code': 'ClassNotSerializable CpsCallFromNonCpsMethod ExpressionInCpsMethodNotSerializable ForbiddenCallInCpsMethod ParameterOrReturnTypeNotSerializable',
    'needs a report on test coverage': 'CrapMetric',
}
# and one that it has under another name
OTHER_NAME = {'SpockMissingAssert': 'SpockUnassertedCondition'}


def ngl_rules():
    """The rules in the configuration "all" of npm-groovy-lint."""
    j = json.load(open(f'{A.ngl}/npm-groovy-lint/lib/.groovylintrc-all.json'))['rules']
    return {r.split('.')[-1] for r in j}


def codenarc_rules():
    """The rules in the rule sets of npm-groovy-lint's CodeNarc: some are not in its configuration "all"."""
    d = f'{A.ngl}/npm-groovy-lint/lib/java'
    with zipfile.ZipFile(f'{d}/{next(f for f in os.listdir(d) if f.startswith("CodeNarc-"))}') as z:
        sets = [z.read(n).decode() for n in z.namelist() if re.fullmatch(r'rulesets/[\w-]+\.xml', n)]
    return set(re.findall(r'''class=['"]org\.codenarc\.rule\.\w+\.(\w+)Rule['"]''', ''.join(sets)))


def reports(p, kind):
    """npm-groovy-lint's reports in out/PROJECT.kind.json, as file -> [(rule, line, message)]. One is counted once: it
    follows links, so a file that a link in the project leads to is read twice."""
    d = where(p) if kind == 'ngl' else os.path.normpath(f'{W}/run/src/{p[2]}')
    return {os.path.relpath(f, d): list(dict.fromkeys((e['rule'], int(e['line']), e['msg'].strip()) for e in v['errors']))
            for f, v in json.load(open(out(p, kind)))['files'].items()}


def load(p):
    """The reports of both, as file -> [(rule, line, message)], and what each did with each file."""
    n = collections.defaultdict(list, reports(p, 'ngl'))
    g, state = collections.defaultdict(list), {}
    for kind in 'gf', 'gfx':
        s = open(out(p, kind)).read()
        for f in json.loads(s)['files'] if s else []:
            k = os.path.normpath(f['path'])
            state[k] = 'not picked' if kind == 'gfx' else 'read'
            if f['status'] in ('skipped', 'error'):
                state[k] = f['skip_reason']
            g[k] += dict.fromkeys((e['rule'], e['line'], e['message']) for e in f['diagnostics'])
    return n, g, state


def literal(m):
    """What a Duplicate...Literal report is about, so that only reports on the same one are paired."""
    x = re.search(r'Literal:(.*)$|`(.*)`|^List \[(.*)\]', m)
    return next(g for g in x.groups() if g is not None).replace('\\n', '\n').strip(' "\'\n') if x else ''


def pairs(a, b, near):
    """Take the reports of one rule in one file that both have, at most `near` lines apart."""
    both = []
    for x in list(a):
        dup = x[0].startswith('Duplicate') and x[0].endswith('Literal')
        fits = [y for y in b if y[0] == x[0] and (near and dup or abs(y[1] - x[1]) <= near)
                and (not dup or x[0] in ('DuplicateListLiteral', 'DuplicateMapLiteral') or literal(x[2]) == literal(y[2]))]
        if fits:
            m = min(fits, key=lambda y: abs(y[1] - x[1]))
            a.remove(x)
            b.remove(m)
            both.append((x, m))
    return both


# --- why the two differ --------------------------------------------------------------------

LACKS, LAYOUT, BUILD, OURS, THEIRS, PURPOSE, LINE = 'no such rule', 'layout', 'not searched', 'groovyfmt is wrong', 'CodeNarc or npm-groovy-lint is wrong', 'different on purpose', 'another line'

# Reports only npm-groovy-lint makes: rule, what the line has to match, group, cause. The first that fits counts.
# Each cause was found by reading reports; one that fits none is printed as not explained.
MISSED = [
    ('Empty(Catch|Else|Try|Finally)Block|Empty(If|While|For)Statement|EmptyMethod', '', PURPOSE, 'a block with only a comment is not empty'),
    ('EmptyClass', '', PURPOSE, 'a class with a comment or a parent is left alone'),
    ('UnnecessaryBooleanExpression', r'\|\|', PURPOSE, 'the columns of a Spock data table'),
    ('BuilderMethodWithSideEffects', r'''void ['"]''', PURPOSE, 'a Spock feature named "create ..."'),
    ('DeadCode', r'^\s*break', PURPOSE, 'a break after a return or throw in a switch'),
    ('UnnecessaryGroovyImport', '', PURPOSE, 'an import in a file with a star import may be needed'),
    ('CompileStatic', '', PURPOSE, 'a script is not a class to annotate'),
    ('VariableName', '@.*Field', PURPOSE, "a script's @Field is a field, not a variable"),
    ('UnusedVariable', r'\b_\s*$|\b_\b', PURPOSE, '`@Library(...) _`'),
    ('UnusedVariable', r'def\s*\(', PURPOSE, 'a part of `def (a, b) = ...`'),
    ('AssignmentInConditional', r'\(\(|&& *\(', PURPOSE, 'an assignment in parentheses of its own'),
    ('AssignmentInConditional', r'=~', PURPOSE, 'a match whose groups are read after it'),
    ('BitwiseOperatorInConditional', '', PURPOSE, 'a test of bits'),
    ('ConsecutiveLiteralAppends', '', PURPOSE, 'append of a class that builds no text'),
    ('UnnecessaryModOne', '', PURPOSE, 'the part of a decimal after the point'),
    ('BrokenOddnessCheck', r'size\(\)|length', PURPOSE, 'a size is never negative'),
    ('FactoryMethodName', r'''(void|def) ['"]''', PURPOSE, 'a Spock feature named "create ..."'),
    ('GetterMethodCouldBeProperty', '', PURPOSE, 'an interface has no properties'),
    ('ConfusingMultipleReturns', '', PURPOSE, '`int i, n = 0` has a type'),
    ('ChainedTest', '', PURPOSE, 'a test has no result to use'),
    ('GrailsServletContextReference', '', PURPOSE, 'a file or path of the application'),
    ('GStringExpressionWithinString', '', PURPOSE, r'an escaped `\${x}` is meant'),
    ('UnnecessaryGetter', r'isEmpty\(\)', PURPOSE, '`isEmpty()` is not a property of a list'),
    ('UnnecessaryObjectReferences', '==|instanceof', PURPOSE, 'comparisons in a Spock spec are not calls'),
    ('ReturnsNullInsteadOfEmptyCollection|ReturnNullFromCatchBlock', r'return\s*$', PURPOSE, 'a `return` without a value'),
    ('UnnecessarySelfAssignment', r'^\s*(def|[A-Z]\w*)\s', PURPOSE, '`def x = x` copies a script variable'),
    ('ParameterAssignmentInFilterClosure', '', PURPOSE, 'an assignment that is not the answer of the closure'),
    ('CompareToWithoutComparable', '', PURPOSE, 'a class with an interface, which may be the Comparable'),
    ('MultipleUnaryOperators', '!!', PURPOSE, '`!!` is for DoubleNegative'),
    ('JUnitPublicProperty', '', PURPOSE, 'a property of a Spock spec, the usual way to set up what a feature uses'),
    ('EqualsAndHashCode', '', PURPOSE, 'a hashCode without equals, in a class with a parent'),
    ('UnusedMethodParameter', '', PURPOSE, 'the name is in the method, as text'),
    ('SerializableClassMustDefineSerialVersionUID', r'\btrait\b', THEIRS, 'a trait, which cannot hold a serialVersionUID'),
    ('DuplicateNumberLiteral', '', THEIRS, 'numbers the configuration ignores as a JSON list ([0, 1])'),
    ('DuplicateImport|UnusedImport', '@Grab', THEIRS, 'an import that @Grab stands for'),
    ('UnusedObject', '->', THEIRS, 'the value of a lambda'),
    ('JUnitTestMethodWithoutAssert', '', THEIRS, 'a Spock feature, which asserts in its `then:` or `expect:` block'),
    ('UnusedImport', '', OURS, 'an import whose class is only used by its full name'),
    ('DuplicateStringLiteral', "'(false|true)'", THEIRS, "'false' is taken for the same as false"),
]
EXTRA = [
    ('UnusedImport', '', THEIRS, "the import's name is only a part of another word"),
    ('AssignmentToStaticFieldFromInstanceMethod', '', THEIRS, "a script's static @Field is missed"),
    ('UnusedVariable', r'=\s*\w+(\s*\{|\()', THEIRS, 'a variable whose only use is in its own value, where Groovy does not know it yet'),
    ('ParameterReassignment', '', THEIRS, 'a parameter of a constructor'),
    ('NoJavaUtilDate', '', THEIRS, 'a `new Date()` in an argument of a call'),
    ('UnnecessarySetter', '', PURPOSE, 'a setter call in a closure is reported too'),
    ('Block(Starts|Ends)WithBlankLine', '', PURPOSE, 'a block whose header takes several lines is reported too'),
]
NOT_GROOVY = re.compile(r'Unexpected (input|character)|token recognition error')
UNRESOLVED = re.compile(r'Apparent variable|type parameters?\)|Static type checking|Unable to load class')


def used_elsewhere(d, f, name, line, seen={}):
    """Whether Groovy code of the project other than the member's own declaration calls or reads it."""
    if d not in seen:
        seen[d] = {x: open(f'{d}/{x}', errors='replace').read() for x in ngl_files(d)}
    word = re.compile(r'\.\s*' + name + r'\b|\b' + name + r'\s*\(')
    own = seen[d][f].split('\n')
    own[line - 1] = ''
    if re.search(r'(?<![\w.])' + name + r'\b(?!\()', re.sub(r"//.*|'[^']*'|\"[^\"$]*\"", '', '\n'.join(own))):
        return True
    return any(word.search(re.sub(r'(?m)^\s*(private|//|\*).*$', '', '\n'.join(own) if x == f else s)) for x, s in seen[d].items() if name in s)


def missed(p, f, r, l, m, lines, st, broken):
    s = lines[l - 1] if 0 < l <= len(lines) else ''
    if r == 'NglParseError':
        if UNRESOLVED.search(m):
            return THEIRS, 'NglParseError: a class of another file or library is taken for an error'
        if 'already contains' in m and f.endswith('.nf'):
            return THEIRS, 'NglParseError: names that Nextflow accepts'
        if 'returns void' in m:
            return THEIRS, 'NglParseError: a void method that returns a value, in a Jenkins pipeline, where that works'
        if '#include' in m:
            return THEIRS, "NglParseError: Hubitat's #include"
        if NOT_GROOVY.search(m):
            return OURS, 'a syntax error that groovyfmt reads as code'
        return None
    if r in FORMATTER:
        return LAYOUT, 'a report on layout, which `groovyfmt --check` covers'
    if r not in RULES[0]:
        return LACKS, 'groovyfmt has no such rule'
    if st != 'read':
        return OURS, 'a rule on lines, in a file that is not Groovy'
    if r in ('UnusedPrivateMethod', 'UnusedPrivateField'):
        if re.search(r'^\s*@(?!SuppressWarnings|Deprecated)', lines[l - 2]):
            return PURPOSE, 'an annotated private member may be used by what reads the annotation'
        n = re.search(r'The (?:method|field) (\w+)', m)[1]
        if used_elsewhere(where(p), f, n, l):
            return THEIRS, 'a private member that other code of the project uses'
        return PURPOSE, 'an unused private member whose name is a word in a string, or in a class that computes names'
    if r == 'UnusedVariable' and not re.search(r'\b_\b|def\s*\(', s):
        n = re.search(r'variable \[(\w+)\]', m)[1]
        after = re.sub(r'(?m)(^|\s)//.*$', '', '\n'.join(lines[l:]))
        if re.match(r'\S', s):
            return PURPOSE, "a script's top-level variable"
        if re.search(r'(?<![\w.$])' + n + r'\s*(=(?!=)|\+=|<<|\+\+)', after):
            return PURPOSE, 'a variable that is only set counts as used'
        if not re.search(r'\b' + n + r'\b', after) and len(re.findall(r'\b' + n + r'\b', s)) == 1:
            return PURPOSE, 'the last statement of a closure or method, whose value is returned'
        return PURPOSE, 'an unused variable whose name is a word in a string, which can be code'
    if r == 'DuplicateImport' and '\n'.join(lines[:l - 1]).count('"""') % 2:
        return THEIRS, 'imports in a string'
    if r == 'UnusedImport' and s in lines[:l - 1]:
        return PURPOSE, 'an unused import that is there twice has one report as unused'
    return next((x[2:] for x in MISSED if re.fullmatch(x[0], r) and re.search(x[1], s)), None)


def extra(p, f, r, l, m, lines, st, broken):
    if broken:
        return THEIRS, 'CodeNarc cannot read the file and runs only its rules on lines'
    return next((x[2:] for x in EXTRA if re.fullmatch(x[0], r) and re.search(x[1], lines[l - 1])), None)


# groovyfmt's reports on what Groovy can't read, which npm-groovy-lint has as NglParseError
SYNTAX = 'ParseError', 'Groovy24EmptyElement', 'UnescapedDollar'
RULES = []


def compare(ps):
    RULES[:] = [gf_rules(), codenarc_rules() | ngl_rules()]
    rows, picked = [], collections.Counter()
    for p in ps:
        n, g, state = load(p)
        theirs_all = set(ngl_files(where(p)))
        for f in sorted(theirs_all | set(g) | set(state)):
            a, b, st = list(n[f]), list(g[f]), state.get(f, 'read')
            lines = open(f'{where(p)}/{f}', errors='replace').read().split('\n')
            def add(r, l, group, cause, m, at='', side='npm'):
                rows.append((p[0], f, r, l, group, cause, at, m, side))
            # files only one of the two reads
            kind = 'both' if st != 'not picked' and f in theirs_all else 'only groovyfmt' if f not in theirs_all else 'only npm-groovy-lint'
            picked[kind] += 1
            if kind == 'only groovyfmt':
                for r, l, m in b:
                    add(r, l, 'only in a file that groovyfmt alone reads', '', m, side='gf')
                continue
            skipped = kind != 'both'
            why = 'a source directory named build is taken for output' if '/build/' in '/' + f else 'the file is not searched for'
            broken = any(r == 'NglParseError' and NOT_GROOVY.search(m) for r, l, m in a)
            # npm-groovy-lint's parse error and ours are the same report, on whatever lines
            for x in [x for x in a if x[0] == 'NglParseError' and NOT_GROOVY.search(x[2])]:
                if any(y[0] in SYNTAX for y in b):
                    a.remove(x)
                    b = [y for y in b if y[0] not in SYNTAX]
                    add(*x[:2], 'same', '', x[2])
            hit = pairs(a, b, 0)
            for (r, l, m), y in hit:
                add(r, l, BUILD if skipped else 'same', why if skipped else '', m)
            # one tool can have a message for each place in the line where the other has one for the line
            line = {x[:2] for x, y in hit if not x[0].startswith('Duplicate')}
            for x in [x for x in a if x[:2] in line]:
                a.remove(x)
                add(*x[:2], BUILD if skipped else 'same', why if skipped else '', x[2])
            b = [x for x in b if x[:2] not in line]
            for (r, l, m), y in pairs(a, b, 25):
                add(r, l, LINE, 'the first line of what is meant, or of its annotations' if not r.startswith('Duplicate') else 'which of the equal literals is the duplicate', m, y[1])
            for r, l, m in a:
                add(r, l, *(missed(p, f, r, l, m, lines, 'read' if skipped else st, broken) or ('NOT EXPLAINED', 'only npm-groovy-lint')), m)
            for r, l, m in b:
                if r not in RULES[1]:
                    add(r, l, "a rule of groovyfmt's own", '', m, side='gf')
                elif not skipped:
                    add(r, l, *(extra(p, f, r, l, m, lines, st, broken) or ('NOT EXPLAINED', 'only groovyfmt')), m, side='gf')
    with open(f'{W}/out/rows.tsv', 'w') as o:
        for r in rows:
            o.write('\t'.join(re.sub(r'\s+', ' ', str(x)) for x in r) + '\n')
    print('files:', dict(picked))
    exits, severity = levels(ps)
    print('exit status:', exits, '\nseverity:', severity)
    save('compare', {'files': picked, 'reports': sum(len(x) for p in ps for x in load(p)[0].values()), 'exits': exits, 'severity': severity,
                     'rows': [[r[4], r[5], r[2], r[0], r[8]] for r in rows]})
    groups = collections.Counter(r[4] for r in rows)
    for k, v in groups.most_common():
        print(f'\n{v:6} {k}')
        for c, w in collections.Counter(r[5] for r in rows if r[4] == k and r[5]).most_common():
            rules = collections.Counter(r[2] for r in rows if r[4] == k and r[5] == c)
            print(f'       {w:5} {c}; {len({r[0] for r in rows if r[4] == k and r[5] == c})} projects: ' + ', '.join(f'{x} {y}' for x, y in rules.most_common(7)))


LEVELS = 'error', 'warning', 'info'


def levels(ps):
    """In how many projects each fails at each level, and how many shared reports have the same severity."""
    exits, severity = {}, collections.Counter()
    for p in ps:
        a = {(os.path.relpath(f, where(p)), e['rule'], int(e['line'])): e['severity'] for f, v in json.load(open(out(p, 'ngl')))['files'].items() for e in v['errors']}
        b = {(os.path.normpath(f['path']), e['rule'], e['line']): e['severity'] for f in json.load(open(out(p, 'gf')))['files'] for e in f['diagnostics']}
        severity.update('same' if a[k] == b[k] else f'{k[1]}: {a[k]}, {b[k]}' for k in a if k in b)
        for i, x in enumerate(LEVELS):
            t, o = ({k[1] for k, s in c.items() if s in LEVELS[:i + 1]} for c in (a, b))
            e = exits.setdefault(x, {'both fail': 0, 'both pass': 0, 'only npm-groovy-lint fails': [], 'only groovyfmt fails': []})
            if bool(t) == bool(o):
                e['both fail' if t else 'both pass'] += 1
            else:
                e['only npm-groovy-lint fails' if t else 'only groovyfmt fails'].append(sorted(t or o))
    return exits, severity


def layout(ps):
    """How many of the reports on layout, which --lint leaves to the formatter, --check has: the same file, the same line."""
    n = collections.defaultdict(collections.Counter)
    files, others = collections.Counter(), 0
    for p in ps:
        d = where(p)
        theirs, _, _ = load(p)
        flagged = {}
        for f in {f for f in theirs if any(r in FORMATTER for r, l, m in theirs[f])}:
            r = subprocess.run([*gf_args(p), '--check', '--diff', '--', f], cwd=d, capture_output=True, text=True, errors='replace')
            at, lines = 0, set()
            for s in r.stdout.split('\n'):
                h = re.match(r'@@ -(\d+)', s)
                if h:
                    at = int(h[1])
                elif at and s[:1] in ('-', ' '):
                    if s[0] == '-':
                        lines.add(at)
                    at += 1
            flagged[f] = (r.returncode, lines)
        if flagged:  # the files --check flags in these projects without a report on layout
            r = subprocess.run([*gf_args(p), '--check', '.'], cwd=d, capture_output=True, text=True, errors='replace')
            found = {os.path.normpath(x) for x in r.stdout.split('\n')}
            others += len(found & set(ngl_files(d)) - {f for f, (code, lines) in flagged.items() if code == 1})
        for f, (code, lines) in flagged.items():
            files[code] += 1
            for r, l, m in theirs[f]:
                if r in FORMATTER:
                    n[r]['the line is in the diff' if l in lines else 'the file is flagged' if code == 1 else 'not flagged'] += 1
    print('files by exit status:', dict(files))
    for r, c in sorted(n.items(), key=lambda x: -sum(x[1].values())):
        print(f'{sum(c.values()):6} {r}: ' + ', '.join(f'{v} {k}' for k, v in c.most_common()))
    total = sum(n.values(), collections.Counter())
    print(f'{sum(total.values()):6} in all: ' + ', '.join(f'{v} {k}' for k, v in total.most_common()))
    print(others, 'other files are flagged')
    save('layout', {'all': sum(total.values()), 'projects': sum(any(r in FORMATTER for v in load(p)[0].values() for r, l, m in v) for p in ps), **total, 'others': others})


KINDS = 'ngl1', 'gf1', 'gff'


def fix(p):
    """The fixes of each on a copy, and again on the result: DIR/fixed/ngl1, ngl2, gf1, gf2, gff, which is gf1
    formatted. Then what npm-groovy-lint reports in ngl1, gf1 and gff."""
    check(p)
    at = lambda k: f'{W}/fixed/{k}/{name(p)}'
    run = f'{W}/run'
    os.makedirs(W + '/fixed', exist_ok=True)
    line = []
    kept = A.keep and os.path.isdir(at('ngl2')) and os.path.exists(out(p, 'after-ngl1'))
    for a, b in () if kept else ((f'{W}/repos/{name(p)}', at('ngl1')), (at('ngl1'), at('ngl2'))):
        t = time.monotonic()
        r = sandboxed(f'{run}/src/{p[2]}', [*ngl_args(p), '--noserver', '--fix', '--failon', 'none', '--output', run + '/fix.json'], out(p, 'fix'), a)
        line.append(f'{time.monotonic() - t:.1f} s, exit {r.returncode}')
        copy(run + '/src', b, like=a)
    for a, b, args in ((f'{W}/repos/{name(p)}', 'gf1', ['--lint', '--fix']), (at('gf1'), 'gf2', ['--lint', '--fix']), (at('gf1'), 'gff', [])):
        copy(a, at(b))
        os.makedirs(at(b) + '/.git', exist_ok=True)  # the root of the project
        r = subprocess.run([*gf_args(p), *args, '.'], cwd=f'{at(b)}/{p[2]}', capture_output=True, text=True, errors='replace')
        if r.returncode > 1:
            print(r.stderr[-500:])
    for k in KINDS[1:] if kept else KINDS:
        o = out(p, 'after-' + k)
        if os.path.exists(o):
            os.remove(o)
        r = sandboxed(f'{run}/src/{p[2]}', [*ngl_args(p), '--noserver', '--failon', 'none', '--output', f'{run}/{os.path.basename(o)}'], o, at(k))
        line.append(f'{k}: {json.load(open(o))["summary"]["totalFoundNumber"] if os.path.exists(o) else r.stderr[-300:]}')
    print(p[0], '; '.join(line), flush=True)


# Reads each file named in a list as Groovy, without compiling it: writes whether that works, and the
# strings in it
PARSE = r"""
import groovy.json.JsonOutput
import org.codehaus.groovy.ast.*
import org.codehaus.groovy.ast.expr.*
import org.codehaus.groovy.control.*
def result = new File(args[1])
new File(args[0]).eachLine('UTF-8') { path ->
    def out = [path: path, error: null, strings: []]
    try {
        def unit = SourceUnit.create(path, new File(path).getText('UTF-8'))
        unit.parse()
        unit.completePhase()
        unit.nextPhase()
        unit.convert()
        def visitor = new ClassCodeVisitorSupport() {
            protected SourceUnit getSourceUnit() { unit }
            void visitConstantExpression(ConstantExpression e) {
                if (e.value instanceof String) { out.strings << e.value }
            }
        }
        unit.AST.classes.each { visitor.visitClass(it) }
        if (unit.errorCollector.hasErrors()) { out.error = unit.errorCollector.errors[0].cause.message }
    } catch (CompilationFailedException e) {
        out.error = e.message.readLines().drop(1).join(' ').take(200)
    }
    result.append(JsonOutput.toJson(out) + '\n', 'UTF-8')
}
"""


def parsed(jar, files):
    """What PARSE says of each file, with the Groovy in `jar`."""
    s = f'{W}/parse.groovy'
    open(s, 'w').write(PARSE)
    cp = os.pathsep.join([jar] + [x for x in jars('groovy-json') if version(x) == version(jar)])
    names, o = f'{W}/parse.txt', f'{W}/out/parsed.json'
    open(names, 'w').write('\n'.join(files) + '\n')
    if os.path.exists(o):
        os.remove(o)
    r = sandboxed(W, [A.java, '-Xmx2g', '-Dgroovy.grape.enable=false', '-cp', cp, 'groovy.ui.GroovyMain', s, names, W + '/run/parsed.json'], o)
    if r.returncode:
        sys.exit(r.stderr[-2000:])
    return {x['path']: x for x in map(json.loads, open(o))}


def jars(kind):
    return sorted(f'{A.groovy}/{f}' for f in os.listdir(A.groovy) if re.fullmatch(kind + r'-[\d.]+\.jar', f))


def version(jar):
    return re.search(r'-([\d.]+)\.jar', jar)[1]


def restore(a, b, was):
    """`b` with the lines of `a` again where `was` says so of the lines before and after."""
    a, b, r = a.split('\n'), b.split('\n'), []
    for kind, i, j, k, l in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
        r += a[i:j] if kind == 'replace' and was('\n'.join(a[i:j]), '\n'.join(b[k:l])) else b[k:l]
    return '\n'.join(r)


# Text to count before and after
COUNTED = {'`==~` in place of `=~`': b'==~', '`SecureRandom` in place of `Random`': b'new SecureRandom()'}

# The kinds of change after which a file no longer parses, each named after its file in comparison-cases, and
# how to undo only that change: one is the cause when the file parses again without it
UNDO = {
    'less-or-equal': lambda a, b: b.replace('< =', '<='),
    'safe-to-string': lambda a, b: re.sub(r'\?(?=\n)', '?.toString()', b),
    'triple-quotes': lambda a, b: restore(a, b, lambda x, y: '"""' in x and "'''" in y),
    'escaped-quote': lambda a, b: restore(a, b, lambda x, y: '\\""' in x and "\\''" in y),
    'nested-new': lambda a, b: restore(a, b, lambda x, y: 'new ArrayList()' in x and '[];' in y),
}


def causes(files):
    """Why each of `files`, (path before, path after), no longer parses, from UNDO."""
    shutil.rmtree(W + '/undone', ignore_errors=True)
    os.makedirs(W + '/undone')
    made = {}
    for i, (a, b) in enumerate(files):
        a, b = (read(x).decode('utf-8', 'replace') for x in (a, b))
        for c, undo in UNDO.items():
            s = undo(a, b)
            if s != b:
                q = f'{W}/undone/{i}-{c}.groovy'
                open(q, 'w', newline='').write(s)
                made[q] = i, c
    t = parsed(jars('groovy')[-1], sorted(made)) if made else {}
    r = {i: 'not explained' for i in range(len(files))}
    for q, (i, c) in made.items():
        if not t[q]['error']:
            r[i] = c
    return [r[i] for i in range(len(files))]


def other_text(lost, made):
    """What happened to the text of a string: `lost` and `made` are the strings only there before, and only there after."""
    if any('${' in x for x in made) and not any('${' in x for x in lost):
        return 'values are no longer filled in'
    bare = lambda x: re.sub(r'\s', '', x)
    return 'other spaces or line breaks' if {bare(x) for x in made} <= {bare(x) for x in lost} else 'other text'


def cases():
    """The fixes of each on the files in comparison-cases."""
    source = os.path.dirname(os.path.realpath(__file__)) + '/comparison-cases'
    d = W + '/cases-'
    sandboxed(W + '/run/src', [NODE, f'{A.ngl}/npm-groovy-lint/lib/index.js', '--javaexecutable', A.java, '--javaoptions=' + JAVA_OPTIONS, '--noserver', '--fix', '--failon', 'none'], f'{W}/run/none', source)
    copy(W + '/run/src', d + 'ngl', like=source)
    copy(source, d + 'gf')
    os.makedirs(d + 'gf/.git')
    subprocess.run([A.groovyfmt, '--lint', '--fix', '.'], cwd=d + 'gf', capture_output=True)
    names = sorted(f for f in os.listdir(source) if f.endswith('.groovy'))
    dirs = {'before': source, 'ngl': d + 'ngl', 'gf': d + 'gf'}
    r = {f[:-7]: {k: {} for k in dirs} for f in names}
    for jar in jars('groovy'):
        t = parsed(jar, [f'{x}/{f}' for x in dirs.values() for f in names])
        for f in names:
            for k, x in dirs.items():
                r[f[:-7]][k][version(jar)] = not t[f'{x}/{f}']['error']
    for f in names:
        a, x = r[f[:-7]], {k: read(f'{v}/{f}').decode().split('\n') for k, v in dirs.items()}
        for k in 'ngl', 'gf':
            a[k + ' diff'] = [s for s in difflib.unified_diff(x['before'], x[k], lineterm='', n=0)][2:]
        print('==', f, {k: a[k] for k in dirs}, *a['ngl diff'], '-- groovyfmt', *a['gf diff'], sep='\n')
    save('cases', r)


def fixed(ps):
    kinds = KINDS
    rows = []
    lost_files, strings = {k: {} for k in kinds}, {k: collections.Counter() for k in kinds}
    n = collections.defaultdict(collections.Counter)
    files = {k: [] for k in ('before', 'ngl2', 'gf2', *KINDS)}
    for p in ps:
        for k in files:
            root = where(p) if k == 'before' else os.path.normpath(f'{W}/fixed/{k}/{name(p)}/{p[2]}')
            files[k] += [(p[0], f, f'{root}/{f}') for f in ngl_files(where(p))]
    text = {k: [read(x[2]) for x in v] for k, v in files.items()}
    trees = {}
    for jar in jars('groovy'):
        want = {x[2] for k in ('before', *kinds) for i, x in enumerate(files[k]) if k == 'before' or text[k][i] != text['before'][i]}
        trees[version(jar)] = parsed(jar, sorted(want))
    for i, (p, f, path) in enumerate(files['before']):
        for k, again in ('ngl1', 'ngl2'), ('gf1', 'gf2'), ('gff', None):
            if text[k][i] == text['before'][i]:
                n[k]['unchanged'] += 1
            else:
                n[k]['changed'] += 1
                for v, t in trees.items():
                    a, b = t[path], t[files[k][i][2]]
                    if b['error'] and not a['error']:
                        n[k][f'no longer parse with Groovy {v}'] += 1
                        lost_files[k][p, f] = path, files[k][i][2]
                        rows.append((k, v, 'no longer parses', p, f, b['error']))
                    if a['error'] and not b['error']:
                        n[k][f'parse with Groovy {v}, and did not'] += 1
                a, b = (list(trees.values())[-1][x]['strings'] for x in (path, files[k][i][2]))
                lost = collections.Counter(a) - collections.Counter(b)
                made = collections.Counter(b) - collections.Counter(a)
                if made and not any(list(trees.values())[-1][x]['error'] for x in (path, files[k][i][2])):
                    n[k]['have a string that was not there'] += 1
                    strings[k][other_text(lost, made)] += 1
                    rows.append((k, '', 'another string', p, f, other_text(lost, made) + ': ' + repr((list(lost)[:3], list(made)[:3]))[:600]))
                for what, x in COUNTED.items():
                    n[k][what] += max(0, text[k][i].count(x) - text['before'][i].count(x))
            if again and text[again][i] != text[k][i]:
                n[k]['change again in a second run'] += 1
                rows.append((k, '', 'not stable', p, f, ''))
    with open(f'{W}/out/fixed.tsv', 'w') as o:
        o.writelines('\t'.join(re.sub(r'\s+', ' ', x) for x in r) + '\n' for r in rows)
    for p in ps:  # --check lists the files that formatting would change again
        r = subprocess.run([*gf_args(p), '--check', '.'], cwd=f'{W}/fixed/gff/{name(p)}/{p[2]}', capture_output=True, text=True, errors='replace')
        again = {os.path.normpath(x) for x in r.stdout.split('\n')} & set(ngl_files(where(p)))
        n['gff']['change again in a second run'] += len(again)
        rows += [('gff', '', 'not stable', p[0], f, '') for f in sorted(again)]
    why = {k: collections.Counter(causes(sorted(v.values()))) for k, v in lost_files.items()}
    for k in kinds:
        print(k, dict(n[k]), dict(strings[k]), dict(why[k]))
    left, unread = {k: {} for k in ('ngl', *(f'after-{k}' for k in kinds))}, collections.Counter()
    projects = {p[0]: {k: [0, 0] for k in left} for p in ps}
    for k in left:
        for p in ps:
            for f, v in reports(p, k).items():
                gone = (p[0], f) in lost_files['ngl1']
                for rule, line, message in v:
                    unread[k] += gone
                    for x in left[k].setdefault(rule, [0, 0]), projects[p[0]][k]:
                        x[0] += 1
                        x[1] += not gone
        print(k, sum(v[0] for v in left[k].values()), 'reports,', sum(v[0] for r, v in left[k].items() if r in FORMATTER), 'on layout,', unread[k], 'in the files that no longer parse')
    for r, v in sorted(left['ngl'].items(), key=lambda x: -x[1][0]):
        c = [left[k].get(r, [0, 0])[1] for k in left]
        if len(set(c)) > 1:
            print(f'  {r}: ' + ' '.join(map(str, c)))
    save('fixed', {'files': len(files['before']), 'n': n, 'strings': strings, 'causes': why, 'left': left, 'projects': projects, 'unread': unread})


# Runs the command in its arguments, and writes the seconds it took and the most memory that all
# processes of the sandbox had together: each one's share (PSS), looked at every 20 ms
MEASURE = r"""
import json, os, resource, subprocess, sys, threading, time
most, done = 0, False
def pss(p):
    try:
        return next(int(l.split()[1]) for l in open(f'/proc/{p}/smaps_rollup') if l.startswith('Pss:'))
    except (OSError, StopIteration):
        return 0
def look():
    global most
    while not done:
        most = max(most, sum(pss(p) for p in os.listdir('/proc') if p.isdigit() and int(p) != os.getpid()))
        time.sleep(.02)
o, times, first, *command = sys.argv[1:]
threading.Thread(target=look).start()
def run():
    t = time.monotonic()
    r = subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
    return round(time.monotonic() - t, 3), r.returncode
warm = [run() for i in range(int(first))]
runs = [run() for i in range(int(times))]
done = True
most = max(most, resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss) # for one that ends before a look
json.dump({'first': warm, 'runs': runs, 'mb': round(most / 1024)}, open(o, 'w'))
"""


def timed(p):
    """Each three times, the machine otherwise idle: npm-groovy-lint starting Java each time, npm-groovy-lint with
    its server, which a first run starts, and groovyfmt."""
    check(p)
    files = [f for f in ngl_files(where(p))]
    size = sum(read(f'{where(p)}/{f}').count(b'\n') for f in files)
    r = {'files': len(files), 'lines': size}
    for k, first, command in (('cold', 0, [*ngl_args(p), '--noserver', '--failon', 'none']),
                              ('server', 1, [*ngl_args(p), '--failon', 'none']),
                              ('groovyfmt', 1, [*gf_args(p), '--lint'])):
        o = out(p, 'time-' + k)
        x = sandboxed(where(p), ['/usr/bin/python3', '-I', '-c', MEASURE, f'{W}/run/{os.path.basename(o)}', '3', str(first), *command], o)
        if x.returncode:
            sys.exit(x.stderr[-1000:])
        m = json.load(open(o))
        r[k] = sorted(t for t, code in m['runs'])[1]
        r[k + ' exit'] = m['runs'][0][1]
        r[k + ' mb'] = m['mb']
        if k == 'server':
            r['server first'] = m['first'][0][0]
    json.dump(r, open(out(p, 'time'), 'w'))
    print(p[0], r, flush=True)


def table(head, rows):
    line = lambda c: '| ' + ' | '.join(str(x) for x in c) + ' |'
    return '\n'.join([line(head), '|' + '---|' + '---:|' * (len(head) - 1), *map(line, rows)])


def num(x):
    return f'{x:,}' if isinstance(x, int) else str(x)


def page():
    """docs/comparison.md: the text of comparison-page.md with a number or table for each {{name}} in it."""
    here = os.path.dirname(os.path.realpath(__file__))
    c, l, f, k = (saved(x) for x in ('compare', 'layout', 'fixed', 'cases'))
    rows = c['rows']  # group, cause, rule, project, whose report
    count = lambda group, side=None: sum(r[0] == group and side in (None, r[4]) for r in rows)
    v = {'groovyfmt': subprocess.run([A.groovyfmt, '--version'], capture_output=True, text=True).stdout.split()[-1],
         'java': re.search(r'"([\d.]+)', subprocess.run([A.java, '-version'], capture_output=True, text=True).stderr)[1],
         'projects': len(PROJECTS), 'files': c['files']['both'], 'files only npm-groovy-lint': c['files'].get('only npm-groovy-lint', 0),
         'files only groovyfmt': c['files'].get('only groovyfmt', 0), 'reports': c['reports'], 'rules': len(gf_rules())}
    mine = [('Both report it on the same line', 'same'), ('On layout: `groovyfmt --check` does this', LAYOUT), ('Both report it, on another line', LINE),
            ('CodeNarc or npm-groovy-lint is wrong', THEIRS), ('Left out on purpose', PURPOSE), ('groovyfmt has no rule for it', LACKS),
            ('In a directory that groovyfmt skips', BUILD), ('groovyfmt misses it', OURS)]
    assert sum(count(g, 'npm') for _, g in mine) == c['reports'], [(g, count(g, 'npm')) for _, g in mine]
    v['reports table'] = table(['Reports of npm-groovy-lint', ''], [(a, num(count(g, 'npm'))) for a, g in mine if count(g, 'npm')] + [('All', num(c['reports']))])
    v['ours table'] = table(['Reports only groovyfmt has', ''], [(a, num(count(g, 'gf'))) for a, g in (
        ('CodeNarc misses it', THEIRS), ("A rule of groovyfmt's own", "a rule of groovyfmt's own"), ('In a file that npm-groovy-lint does not read', 'only in a file that groovyfmt alone reads'),
        ('Reported on purpose', PURPOSE), ('groovyfmt is wrong', OURS)) if count(g, 'gf')])
    for n, g, side in ('purpose', PURPOSE, None), ('theirs', THEIRS, 'npm'), ('theirs missed', THEIRS, 'gf'), ('misses', OURS, None):
        t = collections.Counter(r[1] for r in rows if r[0] == g and side in (None, r[4]))
        v[n + ' table'] = table(['What', 'Reports'], [(a[:1].upper() + a[1:] if a[:1] != '`' else a, num(b)) for a, b in sorted(t.items(), key=lambda x: (-x[1], x[0]))])
        v[n] = sum(t.values())
    v['exits table'] = table(['`--failon`', 'both fail', 'both pass', 'only npm-groovy-lint fails', 'only groovyfmt fails'],
                             [(x, e['both fail'], e['both pass'], len(e['only npm-groovy-lint fails']), len(e['only groovyfmt fails'])) for x, e in c['exits'].items()])
    for x in 'npm-groovy-lint', 'groovyfmt':
        v[f'why only {x} fails'] = ', '.join(sorted({r for e in c['exits'].values() for q in e[f'only {x} fails'] for r in q}))
    v['shared'] = sum(c['severity'].values())
    assert v['shared'] == c['severity'].get('same'), c['severity']  # the page says that all are
    v.update({'layout ' + a: b for a, b in l.items()})
    n, kinds = f['n'], KINDS
    get = lambda k, x: num(n[k].get(x, 0))
    v['fix files'] = f['files']
    left = {a: sum(x[0] for x in b.values()) for a, b in f['left'].items()}
    # in the files that Groovy still reads after the fixes of both
    readable = {a: sum(x[1] for x in b.values()) for a, b in f['left'].items()}
    # the page says who leaves fewer
    assert left['after-gff'] < left['after-ngl1'] and readable['after-gff'] < readable['after-ngl1'], (left, readable)
    lay = {a: sum(x[0] for r, x in b.items() if r in FORMATTER) for a, b in f['left'].items()}
    jars_ = [version(j) for j in jars('groovy')]
    v['fixes table'] = table(['', '`npm-groovy-lint --fix`', '`groovyfmt --lint --fix`', 'and then `groovyfmt`'],
        [('files changed', *(get(k, 'changed') for k in kinds))]
        + [(f'no longer parses with Groovy {j}', *(get(k, f'no longer parse with Groovy {j}') for k in kinds)) for j in jars_]
        + [('text of a string, or the name of a method, is another', *(get(k, 'have a string that was not there') for k in kinds)),
           ('a second run changes it again', *(get(k, 'change again in a second run') for k in kinds)),
           (f'reports left, of {num(left["ngl"])}', *(num(left[f'after-{k}']) for k in kinds)),
           (f'in the files that both leave readable, of {num(readable["ngl"])}', *(num(readable[f'after-{k}']) for k in kinds)),
           (f'reports left on layout, of {num(lay["ngl"])}', *(num(lay[f'after-{k}']) for k in kinds))])
    for a in left:
        v['left ' + a], v['layout left ' + a], v['readable ' + a] = left[a], lay[a], readable[a]
    v['unread gone'] = f['unread']['ngl'] - f['unread']['after-ngl1']
    v.update({'changed ' + a: b for k in ('ngl1',) for a, b in {**n[k], **f['strings'][k]}.items()})
    v.update({'gf ' + a: b for a, b in {**n['gf1'], **f['strings']['gf1']}.items()})
    v['no longer parses'] = max(n['ngl1'].get(f'no longer parse with Groovy {j}', 0) for j in jars_)
    v['groovy versions'] = ' and '.join(jars_)
    v.update({'cause ' + a: f['causes']['ngl1'].get(a, 0) for a in [*UNDO, 'not explained']})
    at = lambda k, r: f['left'][k].get(r, [0, 0])[1]
    for a, x, y in ('only theirs', 'after-ngl1', 'after-gff'), ('only ours', 'after-gff', 'after-ngl1'):
        t = sorted(((r, at('ngl', r), at('after-ngl1', r), at('after-gff', r)) for r in f['left']['ngl'] if at(x, r) < at(y, r) and at(x, r) < at('ngl', r)), key=lambda t: (-abs(t[2] - t[3]), t[0]))
        v[a + ' table'] = table(['Rule', 'before', 'after npm-groovy-lint', 'after groovyfmt'], t)
    # by project: [all, in the files that both leave readable]
    t = [(p, *x['after-ngl1'], *x['after-gff']) for p, x in f['projects'].items()]
    v['projects table'] = table(['Project', 'after npm-groovy-lint', 'after groovyfmt', 'readable files: after npm-groovy-lint', 'after groovyfmt'],
                                [(p, num(a), num(b), num(c), num(d)) for p, a, c, b, d in sorted(t, key=lambda x: (x[1] - x[3], x[0])) if a < b or c < d])
    for x, i in ('', 1), ('readable ', 2):
        v[x + 'projects theirs'], v[x + 'projects ours'] = (sum(w[i] * d < w[i + 2] * d for w in t) for d in (1, -1))
    every = set().union(*f['left'].values())
    t = sorted(((r, at('ngl', r), at('after-ngl1', r), at('after-gff', r)) for r in every if max(at('after-ngl1', r), at('after-gff', r)) > at('ngl', r)), key=lambda t: (-max(t[2:]), t[0]))
    v['more table'] = table(['Rule', 'before', 'after npm-groovy-lint', 'after groovyfmt'], t)
    for a, x in k.items():
        assert all(x['before'].values()) and all(x['gf'].values()), (a, x)
        assert (a in UNDO) != all(x['ngl'].values()), (a, x)
        v['case ' + a] = '```diff\n' + '\n'.join(s for s in x['ngl diff'] if s[:2] != '@@') + '\n```'
    T = [json.load(open(out(p, 'time'))) for p in PROJECTS]
    T.sort(key=lambda t: t['lines'])
    s = lambda x: f'{x * 1000:.0f} ms' if x < .1 else f'{x:.2f} s' if x < 100 else f'{x:.0f} s'
    row = lambda a, t: (a, num(t['files']), num(t['lines']), *(s(t[x]) for x in ('cold', 'server', 'groovyfmt')))
    total = {x: sum(t[x] for t in T) for x in ('files', 'lines', 'cold', 'server', 'groovyfmt')}
    v['time table'] = table(['', 'files', 'lines', 'npm-groovy-lint', 'with its server running', 'groovyfmt'],
                            [row('smallest', T[0]), row('middle', T[len(T) // 2]), row('largest', T[-1]),
                             row('slowest', max(T, key=lambda t: t['server'])), row('all', total)])
    v['memory table'] = table(['Most memory', 'npm-groovy-lint', 'with its server running', 'groovyfmt'],
                              [(a, *(f'{num(g(t[x + " mb"] for t in T))} MB' for x in ('cold', 'server', 'groovyfmt'))) for a, g in (('in the smallest run', min), ('in the largest run', max))])
    v['server first'] = s(max(t['server first'] for t in T))
    have, theirs, codenarc = gf_rules(), ngl_rules(), codenarc_rules()
    no_rule = sorted(' '.join(NO_RULE.values()).split())
    # the page says that groovyfmt covers every rule of npm-groovy-lint, and what of CodeNarc's it doesn't
    assert not theirs - have - FORMATTER and not count(LACKS), (theirs - have - FORMATTER, count(LACKS))
    assert sorted(codenarc - have - FORMATTER - set(OTHER_NAME)) == no_rule and set(OTHER_NAME.values()) <= have, codenarc - have - FORMATTER
    v.update({'their rules': len(theirs), 'rules of the same name': len(theirs & have), 'rules for the formatter': len(theirs & FORMATTER),
              'rules of codenarc': len(codenarc), 'rules left out': len(no_rule), 'no rule list': '\n'.join(f'  - {len(x.split())} {why}: {", ".join(x.split())}' for why, x in NO_RULE.items())})
    v['cores'] = os.cpu_count()
    v.update({'total ' + x: s(total[x]) for x in ('cold', 'server', 'groovyfmt')})
    if A.release:
        v['groovyfmt'] = A.release
    if A.commit:
        v['groovyfmt'] = f'at commit {A.commit}, after {v["groovyfmt"]},'
    v['date'] = time.strftime('%Y-%m-%d', time.gmtime(os.path.getmtime(f'{W}/out/sum-compare.json')))
    v['same'], v['layout stays'] = count('same', 'npm'), l['the line is in the diff'] + l['the file is flagged']
    v['stays'] = round(100 * (v['same'] + v['layout stays']) / c['reports'])
    v['compile reports'] = sum(r[0] == THEIRS and r[2] == 'NglParseError' for r in rows)
    v['memory'] = round(os.sysconf('SC_PAGE_SIZE') * os.sysconf('SC_PHYS_PAGES') / 1e9)
    v['cpu'] = os.uname().machine
    v['node'] = subprocess.run([NODE, '--version'], capture_output=True, text=True).stdout.strip().lstrip('v')
    v['repositories table'] = '\n'.join(f'- [{p[0]}](https://github.com/{p[0]}/tree/{p[1]})' + ('' if p[2] == '.' else f', only `{p[2]}`') for p in sorted(PROJECTS, key=lambda p: p[0].lower()))
    used = set()
    def put(m):
        used.add(m[1])
        return num(v[m[1]])
    text = re.sub(r'\{\{(.+?)\}\}', put, open(here + '/comparison-page.md').read())
    with open(os.path.dirname(here) + '/docs/comparison.md', 'w') as o:
        o.write(text)
    print('docs/comparison.md written; not used:', ', '.join(sorted(set(v) - used)))


for step in A.steps:
    os.makedirs(W + '/out', exist_ok=True)
    if step in ('cases', 'page'):
        {'cases': cases, 'page': page}[step]()
        continue
    if step in ('compare', 'layout', 'fixed'):
        {'compare': compare, 'layout': layout, 'fixed': fixed}[step](P)
        continue
    for p in P:
        {'fetch': fetch, 'ngl': ngl, 'gf': gf, 'fix': fix, 'time': timed}[step](p)
