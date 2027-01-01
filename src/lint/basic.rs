//! CodeNarc's `basic` rules that the syntax tree decides alone, plus the checks from
//! `naming`, `design`, `exceptions` and `unnecessary` that need no type information.
//! Semantics follow each rule's CodeNarc implementation and tests (`org.codenarc.rule.*`);
//! where groovyfmt differs, the doc comment says why. The rules are in the modules below, by
//! theme; this one holds their table and hands each node to them.

mod conditions;
mod equality;
mod exceptions;
mod numbers;
mod values;

use super::ast::{Lazy, first_named, is_method, types_around, variables};
use super::{Rule, Violation, at, is_empty_block, quoted};
use crate::text;
use conditions::{
    assert_message_as_condition, bitwise_condition, broken_null_check, broken_oddness,
    case_converted, constant_equals, constant_ternary, constant_truth, contradictory,
    double_negative, env_boolean, if_chain, in_not, instanceof_not, size_check, two_constants,
};
use equality::{equals_and_hash_code, method};
use exceptions::{
    dead_code, exception_not_thrown, finally, missing_new, returns_nothing, returns_value,
    void_returns,
};
use numbers::{
    big_decimal, integer_get_integer, mod_one, random_cast, random_field, random_returned,
};
use std::collections::HashSet;
use tree_sitter::Node;
use values::{
    duplicate_set_value, empty_element, local_called, modified_while_iterating, regex_pattern,
    remove_all_on_self, string_format, string_left_shift,
};

pub(super) const RULES: &[Rule] = &[
    // Bugs the syntax shows (src/lint/basic.rs)
    Rule {
        name: "DeadCode",
        default: true,
        description: "a statement after return, throw, break or continue in the same block, on a later line (not a declaration, a labeled statement, or a break right after a return or throw)",
        why: "Code after a `return`, `throw`, `break` or `continue` never runs: it is left over from an edit, or the jump is in the wrong place.",
        bad: "def check(x) {\n    return x > 0\n    log.info 'checked'\n}",
        good: "def check(x) {\n    log.info 'checked'\n    return x > 0\n}",
        fixable: false,
    },
    Rule {
        name: "DuplicateSetValue",
        default: false,
        description: "a list literal made a Set (`[...] as Set`) with the same constant twice (off by default: tests repeat values on purpose to check that a set drops them)",
        why: "A set keeps one copy of each value, so the second copy is dropped: usually a typo for another value.",
        bad: "def stages = ['build', 'test', 'build'] as Set",
        good: "def stages = ['build', 'test', 'deploy'] as Set",
        fixable: false,
    },
    Rule {
        name: "EqualsAndHashCode",
        default: true,
        description: "a class defining equals(Object) without hashCode()",
        why: "Equal objects must have equal hash codes; with a custom equals and the inherited identity hashCode, equal objects land in different buckets, so maps and sets misbehave.",
        bad: "class Point {\n    int x\n    boolean equals(Object o) { o instanceof Point && o.x == x }\n}",
        good: "class Point {\n    int x\n    boolean equals(Object o) { o instanceof Point && o.x == x }\n    int hashCode() { x }\n}",
        fixable: false,
    },
    Rule {
        name: "EqualsOverloaded",
        default: true,
        description: "an equals method whose one parameter is typed other than Object, so it overloads equals instead of overriding it",
        why: "`equals(Point p)` is a new method, not an override: `contains`, map and set lookups, and `==` with anything but a `Point`, still call `equals(Object)` and never see it.",
        bad: "class Point {\n    int x\n    boolean equals(Point p) { p.x == x }\n    int hashCode() { x }\n}",
        good: "class Point {\n    int x\n    boolean equals(Object o) { o instanceof Point && o.x == x }\n    int hashCode() { x }\n}",
        fixable: false,
    },
    Rule {
        name: "ReturnFromFinallyBlock",
        default: true,
        description: "a return in a finally block",
        why: "A `return` in `finally` replaces whatever the `try` returned and silently discards any exception it threw.",
        bad: "def read() {\n    try {\n        return load()\n    } finally {\n        return null\n    }\n}",
        good: "def read() {\n    try {\n        return load()\n    } finally {\n        close()\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "ThrowExceptionFromFinallyBlock",
        default: false,
        description: "a throw in a finally block (not one a catch inside the finally handles) (off by default: rethrowing a saved exception after cleanup is a common idiom)",
        why: "An exception thrown from `finally` replaces the one the `try` threw, which is the one that explains the failure.",
        bad: "try {\n    run()\n} finally {\n    throw new IllegalStateException('cleanup failed')\n}",
        good: "try {\n    run()\n} finally {\n    cleanup()\n}",
        fixable: false,
    },
    Rule {
        name: "AssertWithinFinallyBlock",
        default: false,
        description: "an assert in a finally block (off by default: tests check state after cleanup this way on purpose)",
        why: "A failing `assert` in `finally` throws and replaces the exception the `try` may have thrown.",
        bad: "try {\n    run()\n} finally {\n    assert done\n}",
        good: "try {\n    run()\n} finally {\n    cleanup()\n}\nassert done",
        fixable: false,
    },
    Rule {
        name: "EmptySwitchStatement",
        default: true,
        description: "a switch with no cases",
        why: "A `switch` with no cases does nothing: an unfinished edit.",
        bad: "switch (env) {\n}",
        good: "switch (env) {\n    case 'prod': deploy(); break\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyStaticInitializer",
        default: true,
        description: "an empty static { } block in a class",
        why: "An empty static initializer does nothing and can be removed.",
        bad: "class Config {\n    static {\n    }\n}",
        good: "class Config {\n}",
        fixable: false,
    },
    Rule {
        name: "EmptyInstanceInitializer",
        default: true,
        description: "an empty { } instance initializer in a class",
        why: "An empty instance initializer does nothing and can be removed.",
        bad: "class Config {\n    {\n    }\n}",
        good: "class Config {\n}",
        fixable: false,
    },
    Rule {
        name: "ConstantTernaryExpression",
        default: false,
        description: "a ternary or elvis whose condition is a constant, so it always picks the same branch (off by default: on real code it found only tests of the ternary itself)",
        why: "With a constant condition, `true ? a : b` is always `a`: a debugging leftover or a typo for a variable.",
        bad: "def level = true ? 'debug' : 'info'",
        good: "def level = verbose ? 'debug' : 'info'",
        fixable: false,
    },
    Rule {
        name: "ConstantAssertExpression",
        default: false,
        description: "an assert whose condition is a constant (off by default: tests use `assert false` and `assert true` on purpose)",
        why: "`assert true` always passes and checks nothing; `assert null` always fails. Assert the condition that should hold.",
        bad: "assert true",
        good: "assert result.ok",
        fixable: false,
    },
    Rule {
        name: "AssertMessageAsCondition",
        default: true,
        description: "`assert 'a', x.name`: a string or number is the condition and the value to check is only the message",
        why: "This is an `assertEquals('a', x.name)` turned into an `assert` by hand. Groovy asserts the part before the comma, here a constant, so the outcome doesn't depend on `x.name`.",
        bad: "assert 'marge', person.name",
        good: "assert person.name == 'marge'",
        fixable: false,
    },
    Rule {
        name: "ComparisonOfTwoConstants",
        default: false,
        description: "a comparison of two constants or literals made of constants (off by default: tests and placeholders (`expect: 1 == 1`) do it on purpose)",
        why: "Comparing two constants always gives the same answer, so one side was meant to be a variable.",
        bad: "if ('prod' == 'prod') {\n    deploy()\n}",
        good: "if (env == 'prod') {\n    deploy()\n}",
        fixable: false,
    },
    Rule {
        name: "BrokenNullCheck",
        default: true,
        description: "`x != null || x.a` or `x == null && x.a`, which dereference x exactly when it is null",
        why: "The right side runs only when `x` is null, so it throws a NullPointerException: `&&` and `||` are swapped.",
        bad: "if (name != null || name.length() > 0) {\n    greet(name)\n}",
        good: "if (name != null && name.length() > 0) {\n    greet(name)\n}",
        fixable: false,
    },
    Rule {
        name: "BrokenOddnessCheck",
        default: false,
        description: "`x % 2 == 1`, which is false for negative odd numbers (off by default: almost every real case is a count that is never negative); not of a `size()` or `length()`",
        why: "For a negative odd `x`, `x % 2` is -1, so the check says it is even. `x % 2 != 0` works for both signs.",
        bad: "if (n % 2 == 1) {\n    odd++\n}",
        good: "if (n % 2 != 0) {\n    odd++\n}",
        fixable: false,
    },
    Rule {
        name: "RemoveAllOnSelf",
        default: true,
        description: "`c.removeAll(c)`",
        why: "`c.removeAll(c)` empties the collection less clearly than `c.clear()`, slower, and some collections throw ConcurrentModificationException.",
        bad: "pending.removeAll(pending)",
        good: "pending.clear()",
        fixable: false,
    },
    Rule {
        name: "ObjectOverrideMisspelledMethodName",
        default: true,
        description: "equal(Object), hashcode(), toSTring() and other misspellings of equals, hashCode and toString",
        why: "A misspelled `hashcode()` or `equal(Object)` doesn't override Object's method, so nothing calls it.",
        bad: "class Point {\n    int x\n    int hashcode() { x }\n}",
        good: "class Point {\n    int x\n    int hashCode() { x }\n}",
        fixable: false,
    },
    Rule {
        name: "ToStringReturnsNull",
        default: false,
        description: "a toString() that returns null, ends in null, or is empty (off by default: on real code it found only test fixtures that return null on purpose)",
        why: "Callers expect `toString()` to return text; null breaks string building and logging with a NullPointerException.",
        bad: "class Job {\n    String name\n    String toString() {\n        return null\n    }\n}",
        good: "class Job {\n    String name\n    String toString() {\n        return \"Job ${name}\"\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "MissingNewInThrowStatement",
        default: true,
        description: "`throw SomeException(...)` or `throw SomeException` without new (a capitalized name ending in Exception, Failure or Fault)",
        why: "Without `new`, Groovy calls a method named `RuntimeException`, which doesn't exist, so the error path throws MissingMethodException and hides the real cause.",
        bad: "throw IllegalStateException('no target')",
        good: "throw new IllegalStateException('no target')",
        fixable: false,
    },
    Rule {
        name: "ExceptionNotThrown",
        default: true,
        description: "a catch block ending in `new SomeException(...)` that isn't thrown (or returned as the method's value)",
        why: "Creating an exception does nothing until it is thrown; without `throw` the error is swallowed.",
        bad: "void run() {\n    try {\n        work()\n    } catch (IOException e) {\n        new IllegalStateException(e)\n    }\n}",
        good: "void run() {\n    try {\n        work()\n    } catch (IOException e) {\n        throw new IllegalStateException(e)\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "BigDecimalInstantiation",
        default: false,
        description: "new BigDecimal(1.1): a BigDecimal made from a double literal, which is inexact (off by default: on real code it found only tests of BigDecimal itself, with values a double holds exactly)",
        why: "A decimal literal passed to the BigDecimal constructor goes through a double first, so `new BigDecimal(0.1)` is 0.1000000000000000055511151231257827. Pass the number as a String to get exactly the digits written.",
        bad: "def rate = new BigDecimal(0.1)",
        good: "def rate = new BigDecimal('0.1')",
        fixable: false,
    },
    Rule {
        name: "BitwiseOperatorInConditional",
        default: false,
        description: "`|` or `&` in an if, while, ternary or elvis condition; not one that tests bits, `(flags & MASK) != 0` or `flags & 0x01` (off by default: `if (flags & MASK)` is meant too)",
        why: "`|` and `&` evaluate both sides and are easily typed for `||` and `&&`. If the bitwise operation is meant, a variable holding its result says so.",
        bad: "if (ready | retry) {\n    run()\n}",
        good: "if (ready || retry) {\n    run()\n}",
        fixable: false,
    },
    Rule {
        name: "DoubleNegative",
        default: false,
        description: "`!!x` or `!(!x)` (off by default: `!!x` is a common way to turn a value into a boolean)",
        why: "A double negative is hard to read. Where it turns a value into a boolean, `x as boolean` says so.",
        bad: "def found = !!result",
        good: "def found = result as boolean",
        fixable: false,
    },
    Rule {
        name: "EmptySynchronizedStatement",
        default: false,
        description: "a synchronized block with nothing in it (off by default: real code gave nothing to measure it on)",
        why: "A `synchronized` block with nothing in it takes and releases a lock and does nothing else: an unfinished edit, or a misguided attempt at a memory barrier.",
        bad: "synchronized (lock) {\n}",
        good: "synchronized (lock) {\n    count++\n}",
        fixable: false,
    },
    Rule {
        name: "ForLoopShouldBeWhileLoop",
        default: false,
        description: "for (; condition;) with only a condition (off by default: a style preference)",
        why: "A `for` loop without an initializer or an update is a `while` loop written in a harder way.",
        bad: "for (; it.hasNext();) {\n    process(it.next())\n}",
        good: "while (it.hasNext()) {\n    process(it.next())\n}",
        fixable: false,
    },
    Rule {
        name: "IntegerGetInteger",
        default: false,
        description: "Integer.getInteger(name), which reads a system property (off by default: on real code it found mostly deliberate reads of system properties)",
        why: "`Integer.getInteger(s)` doesn't parse `s`: it reads the system property named `s`. That reads like parsing, and it is sometimes called by mistake for `Integer.parseInt(s)`.",
        bad: "def port = Integer.getInteger(text)",
        good: "def port = Integer.parseInt(text)",
        fixable: false,
    },
    Rule {
        name: "NegatedInCheck",
        default: true,
        description: "`!x in xs`, which tests whether the boolean `!x` is in xs",
        why: "`!` binds tighter than `in`, so `!name in ['a', 'b']` asks whether `true` or `false` is in the list: false for this list, whatever `name` is. Groovy 2.4, 3 and 4 all read it so. Put the membership test in parentheses, or use `!in` (Groovy 3 and later).",
        bad: "if (!name in ['admin', 'root']) {\n    allow(name)\n}",
        good: "if (!(name in ['admin', 'root'])) {\n    allow(name)\n}",
        fixable: false,
    },
    Rule {
        name: "UnintendedRegexPattern",
        default: true,
        description: "`s.split('.')`, `s.split('|')`, `s.replaceAll('.', r)` or `s.replaceFirst('|', r)`: a quoted `.` or `|` given where a regular expression is read. Not slashy strings, a `split` on `Pattern.compile(...)` or `Splitter.on(...)`, or `replaceAll('.', c)` with one character `c` that isn't a separator (` `, `=`, `X`), which builds a run as long as the text on purpose; `_ - / : , ; |` still count as a dot meant to become a separator",
        why: "`split`, `replaceAll` and `replaceFirst` read their first argument as a regular expression, where `.` matches any character and `|` matches the empty string. `'a.b'.split('.')` gives an empty array and `'a.b'.replaceAll('.', '-')` gives `---`. Escape it (`'\\\\.'`), or use `tokenize('.')` or `replace('.', '-')`, which take plain text.",
        bad: "def parts = version.split('.')",
        good: "def parts = version.tokenize('.')",
        fixable: false,
    },
    Rule {
        name: "ContradictoryComparison",
        default: true,
        description: "`x == a && x == b` (never true) or `x != a || x != b` (always true) for two different constants a and b (strings, integers, booleans or null) and the same name or property chain x",
        why: "A value can't equal two different constants at once, so `x != 'a' || x != 'b'` is true for every `x` and `x == 1 && x == 2` is never true. The other operator was meant: `x != 'a' && x != 'b'`, or `x == 1 || x == 2`.",
        bad: "if (mode != 'heat' || mode != 'cool') {\n    turnOff()\n}",
        good: "if (mode != 'heat' && mode != 'cool') {\n    turnOff()\n}",
        fixable: false,
    },
    Rule {
        name: "ImpossibleSizeCheck",
        default: true,
        description: "`x.size() >= 0` (always true) or `x.size() < 0` (never true), also with `length()` or with 0 on the left, in the condition of an `if`, `while`, `for`, ternary or elvis. Not an always true one inside `&&` or a never true one inside `||`, where it changes nothing, and not in an assertion or a Spock condition, where tests write it on purpose to check only that the call succeeds",
        why: "A size or a length is never negative, so the comparison has one answer for every `x` and the branch always runs, or never does. Compare with what was meant, often `> 0`.",
        bad: "if (failed.size() >= 0) {\n    report(failed)\n}",
        good: "if (failed.size() > 0) {\n    report(failed)\n}",
        fixable: false,
    },
    Rule {
        name: "CaseConvertedComparison",
        default: true,
        description: "`s.toLowerCase() == 'Text'` with an uppercase ASCII letter in the string, or `s.toUpperCase() == 'text'` with a lowercase one (also `!=` and `equals`)",
        why: "After `toLowerCase()` the value has no uppercase letters, so it never equals a string that has one: `==` is always false and `!=` always true. Write the string in the same case, or use `equalsIgnoreCase`.",
        bad: "if (mode.toLowerCase() == 'Automatic') {\n    scale()\n}",
        good: "if (mode.toLowerCase() == 'automatic') {\n    scale()\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsEnvBooleanComparison",
        default: true,
        description: "`env.NAME == true` or `env.NAME != false` (either boolean, either side), unless the file declares its own `env` (a variable, parameter, loop variable or `env = ...` binding)",
        why: "Jenkins keeps environment variables as strings, so `env.RELEASE = true` stores `'true'` and `env.RELEASE == true` is always false. Compare with the string (`env.RELEASE == 'true'`), or convert it (`env.RELEASE.toBoolean()`).",
        bad: "if (env.IS_RELEASE == true) {\n    publish()\n}",
        good: "if (env.IS_RELEASE == 'true') {\n    publish()\n}",
        fixable: false,
    },
    Rule {
        name: "StringFormatArguments",
        default: true,
        description: "`String.format` with a literal pattern whose conversions (not `%%` or `%n`) and arguments don't match in number; not a pattern that numbers its arguments (`%1$s`, `%<s`), a spread argument, or one argument for several conversions (it may be an array)",
        why: "Too few arguments throw MissingFormatArgumentException when the line runs; too many are never printed. Either way the message isn't what was meant.",
        bad: "def msg = String.format('%s failed after %d of %d tries', name, tries)",
        good: "def msg = String.format('%s failed after %d of %d tries', name, tries, max)",
        fixable: false,
    },
    Rule {
        name: "ModifiedWhileIterating",
        default: true,
        description: "`for (x in xs)`, `xs.each { }`, `eachWithIndex` or `forEach` whose body adds to, removes from or clears `xs` (or `xs << y`), including closures of methods that run them at once (`collect`, `find`, `with`...). Not a closure that may run later, a nested walk over `xs` (it reports itself), a body declaring its own `xs`, a collection a line of the file names with `Concurrent`, `CopyOnWrite` or `synchronized`, any in a file that names Jenkins' `ExtensionList`, `DescribableList` or `AgentProtocol`, or a change after which the block ends the walk: `throw`, or in a for-in `return` or a `break` of this loop",
        why: "Changing a collection while an iterator walks it makes the next step throw ConcurrentModificationException.",
        bad: "for (job in jobs) {\n    if (job.done) {\n        jobs.remove(job)\n    }\n}",
        good: "jobs.removeIf { it.done }",
        fixable: false,
    },
    Rule {
        name: "DuplicateCondition",
        default: true,
        description: "an `else if` whose condition is the same code as an earlier one in the same chain (comments and layout aside)",
        why: "The earlier branch takes every case the repeated condition matches, so the later branch never runs: usually a copy and paste that should test something else.",
        bad: "if (code == 404) {\n    missing()\n} else if (code == 404) {\n    denied()\n}",
        good: "if (code == 404) {\n    missing()\n} else if (code == 403) {\n    denied()\n}",
        fixable: false,
    },
    Rule {
        name: "RandomDoubleCoercedToZero",
        default: false,
        description: "Math.random() cast to int or long, or assigned to an int or long field or returned from a method returning one (off by default: real code gave nothing to measure it on)",
        why: "`Math.random()` is a double from 0 up to 1, so as an int or a long it is always 0.",
        bad: "int pick = (int) Math.random()",
        good: "int pick = (int) (Math.random() * size)",
        fixable: false,
    },
    Rule {
        name: "UnnecessaryInstanceOfCheck",
        default: true,
        description: "`!x instanceof T`, which tests the boolean `!x`",
        why: "`!` binds tighter than `instanceof`, so `!x instanceof String` asks whether a boolean is a String: always false (always true for Boolean).",
        bad: "if (!value instanceof String) {\n    convert(value)\n}",
        good: "if (!(value instanceof String)) {\n    convert(value)\n}",
        fixable: false,
    },
    Rule {
        name: "UnnecessaryModOne",
        default: false,
        description: "`x % 1` of a size, a whole number or a cast to one, which is always 0 (`x % 1` of anything else may be the part of a decimal after the point)",
        why: "Any whole number modulo 1 is 0, so the check meant is usually `x % 2` or `x & 1`. On a decimal, `x % 1` is its fractional part, so only what is surely a whole number is reported.",
        bad: "if (rows.size() % 1 == 0) {\n    flush()\n}",
        good: "if (rows.size() % 2 == 0) {\n    flush()\n}",
        fixable: false,
    },
    Rule {
        name: "ClassNameSameAsFilename",
        default: false,
        description: "a file holding only one class, interface or enum named differently than the file (off by default: a naming convention)",
        why: "With one class in a file, naming the file after it is how readers and tools find it.",
        bad: "// MathSpec.groovy\nclass MathHelpers {\n}",
        good: "// MathSpec.groovy\nclass MathSpec {\n}",
        fixable: false,
    },
    Rule {
        name: "Groovy24EmptyElement",
        default: true,
        description: "an empty argument, list element or map entry (`foo(a,,b)`, `[a, , b]`, `[a: 1,, b: 2]`), which Groovy 2.4 drops and Groovy 3 and later reject",
        why: "Groovy 2.4 (Hubitat, SmartThings) ignores the extra comma, so it does nothing there, and Groovy 3 and later refuse to compile the file. Removing it changes nothing on 2.4 and makes the code portable.",
        bad: "def modes = [\"off\", \"cool\", , \"heat\"]\nsetModes(modes,, true)",
        good: "def modes = [\"off\", \"cool\", \"heat\"]\nsetModes(modes, true)",
        fixable: true,
    },
];

/// Listed after Spock's rules, where it was added: the order of `lint::RULES` shows in
/// `--rules`, SARIF rule indices and docs/lint.md.
pub(super) const LATE_RULES: &[Rule] = &[
    Rule {
        name: "StringLeftShiftDiscarded",
        default: true,
        description: "`s << x` as a statement on a local String, which builds a new StringBuffer and leaves s unchanged",
        why: "On a String, `<<` returns a new StringBuffer holding both values and never changes the String, so `s << x` on its own line does nothing: whatever it was meant to collect is lost (a test that gathers failures into `s` this way never reports them). Reported only for a local declared `String` or with a plain string literal and never assigned anything else, when the statement's value isn't returned (by a closure, a method or a script). To collect into `s`, start from `new StringBuilder()` or write `s += x`; either changes what later code reading `s` gets, so check it (a string later joined to others may need a separator).",
        bad: "def missing = ''\nfor (name in names) {\n    if (!found(name)) {\n        missing << name << '\\n'\n    }\n}\nif (missing) {\n    throw new IllegalStateException(\"missing:\\n$missing\")\n}",
        good: "def missing = new StringBuilder()\nfor (name in names) {\n    if (!found(name)) {\n        missing << name << '\\n'\n    }\n}\nif (missing) {\n    throw new IllegalStateException(\"missing:\\n$missing\")\n}",
        fixable: false,
    },
    Rule {
        name: "VoidMethodReturnsValue",
        default: true,
        description: "a return with a value in a void method, a constructor or a static initializer",
        why: "Groovy doesn't compile it: `Cannot use return statement with an expression on a method that returns void`. `return null` is allowed. A Jenkins pipeline does run it, as Jenkins rewrites the methods first, so in one only a method with `@NonCPS` is reported.",
        bad: "class Build {\n    void stop(int code) {\n        return code > 0\n    }\n}",
        good: "class Build {\n    boolean stop(int code) {\n        return code > 0\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "UnescapedDollar",
        default: true,
        description: "a `$` in a double-quoted string with neither a name nor `{` after it",
        why: "Groovy doesn't compile the file: in a double-quoted string a `$` starts an interpolation. It is common in shell scripts, `$(date)` or `awk '{print $1}'`. Write `\\$`, or use single quotes when the string has no interpolation.",
        bad: "def day = sh(script: \"echo $(date +%F)\", returnStdout: true)",
        good: "def day = sh(script: \"echo \\$(date +%F)\", returnStdout: true)",
        fixable: false,
    },
    Rule {
        name: "LocalVariableCalled",
        default: true,
        description: "a call by the name of a local variable that holds no closure: `keyAlias keyAlias` or `keyAlias(x)` after `def keyAlias = System.getenv('KEY_ALIAS')`",
        why: "Groovy takes the name for the variable, not for the method or the setting of a build script, and calls `call` on its value. It fails with `No signature of method: java.lang.String.call()`, or with a NullPointerException when the variable is null. In the signing block of an Android build that often shows only when a release is built. Reported when the variable holds a string, number, boolean, list or map, or is the only argument itself. Rename the variable. A rule of groovyfmt's own.",
        bad: "release {\n    def keyAlias = System.getenv('KEY_ALIAS')\n    keyAlias keyAlias\n}",
        good: "release {\n    def releaseAlias = System.getenv('KEY_ALIAS')\n    keyAlias releaseAlias\n}",
        fixable: false,
    },
];

/// The node kinds `check` looks at.
pub(super) const KINDS: &[&str] = &[
    "return_statement",
    "throw_statement",
    "break_statement",
    "continue_statement",
    "finally_clause",
    "switch_block",
    "static_initializer",
    "instance_initializer",
    "cast_expression",
    "ternary_expression",
    "elvis_expression",
    "assert_statement",
    "binary_expression",
    "spaceship_expression",
    "method_invocation",
    "class_declaration",
    "method_declaration",
    "constructor_declaration",
    "throw_statement",
    "catch_clause",
    "object_creation_expression",
    "if_statement",
    "while_statement",
    "unary_expression",
    "synchronized_statement",
    "for_statement",
    "instanceof_expression",
    "membership_expression",
    "parenthesized_type_cast",
    "for_in_statement",
    "field_declaration",
    "argument_list",
    "command_chain",
    "expression_statement",
    "local_variable_declaration",
    "list_literal",
    "map_literal",
    // with some of the above, `ast::TYPES`
    "interface_declaration",
    "trait_declaration",
    "enum_declaration",
    "record_declaration",
    "annotation_type_declaration",
    "enum_constant",
];

/// Ids of the fields read on every binary expression, call and method. By name, each lookup
/// searches the grammar's list of field names.
struct Fields {
    operator: u16,
    function: u16,
    field: u16,
    return_type: u16,
}

fn fields(n: Node) -> &'static Fields {
    static FIELDS: std::sync::OnceLock<Fields> = std::sync::OnceLock::new();
    FIELDS.get_or_init(|| {
        let lang = n.language();
        let id = |name: &str| lang.field_id_for_name(name).map_or(0, |f| f.get());
        Fields {
            operator: id("operator"),
            function: id("function"),
            field: id("field"),
            return_type: id("return_type"),
        }
    })
}

/// `nodes`: the nodes of the kinds in `KINDS`, in preorder.
pub(super) fn check<'a>(
    path: &std::path::Path,
    src: &str,
    tree: &Lazy<'a>,
    nodes: &[Node<'a>],
    v: &mut Vec<Violation>,
) {
    let Some(&first) = nodes.first() else { return };
    let f = fields(first);
    // the ifs of else-if chains already walked from their head (nodes come in preorder)
    let mut chained = HashSet::new();
    let mut concurrent = None;
    let around = std::cell::LazyCell::new(|| types_around(nodes));
    let declared = std::cell::LazyCell::new(|| {
        let of_locals = |d: &&Node| d.kind() == "local_variable_declaration";
        let all = nodes.iter().filter(of_locals).flat_map(|d| variables(*d));
        all.map(|(name, _)| text(name, src)).collect::<HashSet<_>>()
    });
    let pipeline = std::cell::LazyCell::new(|| super::jenkins::is_pipeline(path, tree));
    // the methods around the node that may not return a value; `None` once looked through
    let mut voids: Vec<(usize, Option<Node>)> = Vec::new();
    for &n in nodes {
        let kind = n.kind();
        if kind == "return_statement" && !voids.is_empty() {
            while voids.pop_if(|(end, _)| *end <= n.start_byte()).is_some() {}
            let method = voids.last_mut().map(|(_, m)| m);
            if let Some(m) = method.and_then(|m| m.take_if(|_| returns_value(src, n))) {
                void_returns(src, tree, m, &around, &pipeline, v);
            }
        } else if returns_nothing(src, n, kind, f.return_type) {
            while voids.pop_if(|(end, _)| *end <= n.start_byte()).is_some() {}
            voids.push((n.end_byte(), Some(n)));
        }
        match kind {
            "return_statement" | "break_statement" | "continue_statement" => {
                dead_code(src, tree, n, v);
            }
            "throw_statement" => {
                dead_code(src, tree, n, v);
                missing_new(src, n, v);
            }
            "finally_clause" => finally(tree, n, v),
            "switch_block" if n.named_child_count() == 0 => v.push(at(
                tree.up(n).unwrap_or(n),
                "EmptySwitchStatement",
                "The switch statement is empty; remove it or add the cases it should handle".into(),
            )),
            "static_initializer" if is_empty_block(n.child_by_field_name("body")) => v.push(at(
                n,
                "EmptyStaticInitializer",
                "The static initializer is empty and can be removed".into(),
            )),
            "instance_initializer" if is_empty_block(n.child_by_field_name("body")) => v.push(at(
                n,
                "EmptyInstanceInitializer",
                "The instance initializer is empty and can be removed".into(),
            )),
            "cast_expression" => {
                duplicate_set_value(src, n, v);
                random_cast(src, n, v);
            }
            "parenthesized_type_cast" => random_cast(src, n, v),
            "ternary_expression" => {
                constant_ternary(src, n, v);
                bitwise_condition(n.child_by_field_name("condition"), v);
            }
            "elvis_expression" => {
                constant_ternary(src, n, v);
                bitwise_condition(n.child_by_field_name("value"), v);
            }
            "if_statement" => {
                bitwise_condition(n.child_by_field_name("condition"), v);
                if_chain(src, n, &mut chained, v);
            }
            "while_statement" => bitwise_condition(n.child_by_field_name("condition"), v),
            "for_in_statement" => modified_while_iterating(src, n, &mut concurrent, v),
            "object_creation_expression" => big_decimal(src, n, v),
            "unary_expression" => double_negative(src, n, v),
            "argument_list" | "list_literal" | "map_literal" => empty_element(src, n, v),
            "synchronized_statement" if is_empty_block(n.child_by_field_name("body")) => {
                v.push(at(
                    n,
                    "EmptySynchronizedStatement",
                    "The synchronized statement is empty".into(),
                ));
            }
            "for_statement"
                if n.child_by_field_name("init").is_none()
                    && n.child_by_field_name("update").is_none()
                    && n.child_by_field_name("condition").is_some() =>
            {
                v.push(at(
                    n,
                    "ForLoopShouldBeWhileLoop",
                    "The for loop can be simplified to a while loop".into(),
                ));
            }
            "instanceof_expression" => instanceof_not(src, n, v),
            "membership_expression" => in_not(src, n, v),
            "field_declaration" => random_field(src, n, v),
            "assert_statement" => {
                assert_message_as_condition(n, v);
                if first_named(n).is_some_and(|c| constant_truth(src, c)) {
                    v.push(at(
                        n,
                        "ConstantAssertExpression",
                        "The assert condition is a constant, so it always passes or always fails; assert what should hold".into(),
                    ));
                }
            }
            "binary_expression" => match n.child_by_field_id(f.operator).map_or("", |o| o.kind()) {
                "%" => mod_one(src, n, v),
                "==" => {
                    two_constants(src, n, v);
                    broken_oddness(src, n, v);
                    case_converted(src, n, v);
                    env_boolean(src, tree, n, v);
                }
                "!=" => {
                    two_constants(src, n, v);
                    case_converted(src, n, v);
                    env_boolean(src, tree, n, v);
                }
                "<" | "<=" | ">" | ">=" => {
                    two_constants(src, n, v);
                    size_check(src, tree, n, v);
                }
                "<<" => string_left_shift(src, tree, n, v),
                "||" | "&&" => {
                    broken_null_check(src, n, v);
                    contradictory(src, tree, n, v);
                }
                _ => {}
            },
            "spaceship_expression" => two_constants(src, n, v),
            "command_chain" => local_called(src, tree, n, &declared, v),
            "expression_statement"
                if n.named_child(0).is_some_and(|e| e.kind() == "identifier") =>
            {
                local_called(src, tree, n, &declared, v);
            }
            "method_invocation" => {
                local_called(src, tree, n, &declared, v);
                // `x.removeAll(y)`, `x.equals(y)`, `x.compareTo(y)`
                let method = n
                    .child_by_field_id(f.function)
                    .filter(|x| x.kind() == "field_access")
                    .and_then(|x| x.child_by_field_id(f.field))
                    .map_or("", |x| text(x, src));
                match method {
                    "getInteger" => integer_get_integer(src, n, v),
                    "removeAll" => remove_all_on_self(src, n, v),
                    "equals" => {
                        constant_equals(src, n, v);
                        case_converted(src, n, v);
                        super::general::equals_self(src, tree, n, v);
                    }
                    "compareTo" => {
                        constant_equals(src, n, v);
                        super::general::equals_self(src, tree, n, v);
                    }
                    "split" | "replaceAll" | "replaceFirst" => regex_pattern(src, n, v),
                    "format" => string_format(src, n, v),
                    "each" | "eachWithIndex" | "forEach" => {
                        modified_while_iterating(src, n, &mut concurrent, v)
                    }
                    _ => {}
                }
            }
            "class_declaration" => equals_and_hash_code(src, n, v),
            "method_declaration" => {
                method(src, tree, n, v);
                random_returned(src, n, v);
            }
            "constructor_declaration" if is_method(src, n, &around) => method(src, tree, n, v),
            "catch_clause" => exception_not_thrown(src, tree, n, v),
            _ => {}
        }
    }
}

/// ClassNameSameAsFilename: a file whose only top-level code is one class, interface, enum,
/// trait or annotation type, named other than the file (`Foo.groovy` declaring `class Bar`).
/// A file with any other top-level code is a script, and isn't checked.
pub(super) fn class_name_same_as_filename(
    path: &std::path::Path,
    src: &str,
    root: Node,
    v: &mut Vec<Violation>,
) {
    let Some(file) = path
        .file_name()
        .and_then(|f| f.to_str())
        .filter(|f| !f.is_empty())
    else {
        return;
    };
    let mut c = root.walk();
    let mut types = Vec::new();
    for n in root.named_children(&mut c) {
        match n.kind() {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "trait_declaration"
            | "annotation_type_declaration"
            | "record_declaration" => types.push(n),
            "package_declaration" | "import_declaration" => {}
            k if k.contains("comment") => {}
            _ => return,
        }
    }
    let [only] = types[..] else { return };
    let Some(name) = only.child_by_field_name("name") else {
        return;
    };
    let shown = text(name, src);
    // CodeNarc compares with the file name less its first `.groovy`
    if shown != file.replacen(".groovy", "", 1) {
        let kind = match only.kind() {
            "interface_declaration" | "annotation_type_declaration" => "Interface",
            "enum_declaration" => "Enum",
            _ => "Class",
        };
        v.push(at(
            name,
            "ClassNameSameAsFilename",
            format!("{kind} `{shown}` is the only class in `{file}`. In such a case the file and the class should have the same name.", shown = quoted(shown)),
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::lint;

    fn rules(src: &str, rule: &str) -> Vec<usize> {
        lint(src)
            .expect("parses")
            .into_iter()
            .filter(|v| v.rule == rule)
            .map(|v| v.line)
            .collect()
    }

    #[test]
    fn dead_code() {
        let src = "def f() {\n  return 1\n  println 'x'\n}\ndef g(x) {\n  if (x) return 1\n  2\n}\nwhile (a) {\n  break\n  // why\n}\nreturn\ndef h() { }\nclass K { }\nswitch (x) {\n  case 1:\n    throw new E()\n    foo()\n}\nx = { -> return 1\n 2 }\n";
        assert_eq!(rules(src, "DeadCode"), vec![3, 19, 22]);
        // a labeled statement can be reached by a jump
        assert_eq!(
            rules("def f() {\n  return\n  a: f()\n}\n", "DeadCode"),
            vec![] as Vec<usize>
        );
        // `break` after a return in a switch is a habit; code on the jump's line is left to
        // the grammar, which splits `return pipeline { }` (orca DependentPipelineStarterSpec);
        // a doubled `break` has no such reason and is reported
        let src = "switch (x) {\n  case 1:\n    return 1\n    break\n  case 2:\n    throw new E()\n    break\n}\nx = { _, p ->\n  return pipeline {\n    name = p\n  }\n}\nwhile (a) {\n  break\n  break\n}\n";
        assert_eq!(rules(src, "DeadCode"), vec![16]);
    }

    #[test]
    fn void_method_returns_value() {
        let rule = "VoidMethodReturnsValue";
        // each compiled with Groovy 2.4.21, 3.0.25, 4.0.33 and 5.0.3, which reject it
        for src in [
            "class A { void f() { return 1 } }\n",
            "class A { void f(x) { if (x) { try { return x } finally { } } } }\n",
            "class A { void f(x) { switch (x) { case 1: return 1 } } }\n",
            "class A { void g() { }\n void f() { return g() } }\n",
            "class A { void f() { return null as String } }\n",
            "class A { void f() { return { } } }\n",
            "class A { public <T> void f(T t) { return t } }\n",
            "class A { @Override static final void f() { return 1 } }\n",
            "class A { void 'a b'() { return 1 } }\n",
            "class A { A() { return 1 } }\n",
            "class A { static { return 1 } }\n",
            "trait T { void f() { return 1 } }\n",
            "enum E { X { void f() { return 1 } }\n void f() { } }\n",
            "void f() { return println('x') }\n",
            "class A { static void main(String[] a) { return a.length } }\n",
            "class A { def f() { [1].each { new Runnable() { void run() { return 1 } } } } }\n",
        ] {
            assert_eq!(rules(src, rule).len(), 1, "{src}");
        }
        // and these compile
        for src in [
            "class A { void f() { return } }\n",
            "class A { void f() { return; } }\n",
            "class A { void f() {\n  return\n  g()\n} }\n",
            "class A { void f() { return null } }\n",
            "class A { void f() { return (null) } }\n",
            "class A { void f() { return /* c */ null } }\n",
            "class A { void f() { return // c\n } }\n",
            "class A { Void f() { return 1 } }\n",
            "class A { void f() { 1 } }\n",
            "class A { A() { return null } }\n",
            "class A { void f() { def c = { return 1 } } }\n",
            "class A { void f() { Runnable r = () -> { return 1 } } }\n",
            "class A { void f() { new Object() { def g() { return 1 } } } }\n",
            "class A { void f() { }\n def g() { return 1 } }\n",
            // a method without a type, which the grammar takes for a constructor
            "class A { private static f() { return 1 } }\n",
            // before Groovy 5 this is the script's own `main`
            "static void main(String[] a) { return 1 }\n",
        ] {
            assert_eq!(rules(src, rule), Vec::<usize>::new(), "{src}");
        }
    }

    #[test]
    fn void_methods_in_one_another() {
        let class = "new Object() {\n void g() {\n return 2\n }\n def h() { return 3 }\n }";
        let src = format!("void f() {{\n x.each {{ return 1 }}\n {class}\n return 4\n}}\n");
        assert_eq!(rules(&src, "VoidMethodReturnsValue"), [5, 9]);
        for (open, close, most) in [
            ("void f() { return 1 }\n", "", 8_000),
            ("void f() { x { return 1 } }\n", "", 8_000),
            ("void f() { new A() { ", " }; return 1 }\n", 200),
        ] {
            let run = |n: usize| {
                let src = format!("class B {{\n{}{}}}\n", open.repeat(n), close.repeat(n));
                std::hint::black_box(super::super::lint(&src).unwrap());
            };
            crate::scaling::assert_scales_up_to(open, run, most / 32, most, 4, 8);
        }
    }

    #[test]
    fn void_method_of_a_shared_library() {
        let root = std::env::temp_dir().join(format!("groovyfmt-library-{}", std::process::id()));
        let src = "class A {\n void f() { return 1 }\n @NonCPS\n void g() { return 1 }\n}\n";
        for d in [
            "lib/src/org/x",
            "lib/vars",
            "text/src",
            "text/vars",
            "app/src",
        ] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("lib/vars/deploy.groovy"), "").unwrap();
        std::fs::write(root.join("text/vars/deploy.txt"), "").unwrap();
        // the file itself needn't be on disk, as with stdin
        let found = [
            "lib/src/org/x/A.groovy",
            "lib/test/../src/A.groovy",
            "lib/test/A.groovy",
            "text/src/A.groovy",
            "app/src/A.groovy",
        ]
        .map(|path| {
            let found = super::super::lint_file(&root.join(path), src).unwrap();
            let lines = found.iter().filter(|v| v.rule == "VoidMethodReturnsValue");
            (path, lines.map(|v| v.line).collect::<Vec<_>>())
        });
        std::fs::remove_dir_all(&root).unwrap();
        let want = [vec![4], vec![4], vec![2, 4], vec![2, 4], vec![2, 4]];
        assert_eq!(found.clone().map(|(_, lines)| lines), want, "{found:?}");
    }

    /// Jenkins rewrites the methods of a pipeline (workflow-cps's `CpsTransformer`): the body
    /// becomes a `throw`, and what it returned the value of the call.
    #[test]
    fn void_method_of_a_pipeline() {
        let src = "void call() { return 1 }\n@NonCPS\nvoid f() { return 1 }\n";
        for (path, want) in [
            ("vars/build.groovy", vec![3]),
            ("Jenkinsfile", vec![3]),
            ("a/build.groovy", vec![1, 3]),
            ("a/build.jenkins", vec![3]),
        ] {
            let found = super::super::lint_file(std::path::Path::new(path), src).unwrap();
            let lines = found.iter().filter(|v| v.rule == "VoidMethodReturnsValue");
            assert_eq!(lines.map(|v| v.line).collect::<Vec<_>>(), want, "{path}");
        }
        // a pipeline under any name shows it at its top level
        for (code, found) in [
            ("pipeline { }", 0),
            ("node('linux') { sh 'x' }", 0),
            ("node { sh 'x' }", 0),
            ("@Library('x') _", 0),
            ("library 'x'", 0),
            ("return this", 0),
            ("return /* c */ this", 0),
            ("return this;\n// end", 0),
            ("if (a) { return this }", 1),
            ("return that", 1),
            ("nodes()", 1),
            ("def f() { node('x') }", 1),
        ] {
            let src = format!("void f() {{ return 1 }}\n{code}\n");
            assert_eq!(rules(&src, "VoidMethodReturnsValue").len(), found, "{code}");
        }
    }

    /// #212: Groovy 4's `String.leftShift` returns a new StringBuffer.
    #[test]
    fn string_left_shift_discarded() {
        let rule = "StringLeftShiftDiscarded";
        // in a loop, an if in a loop, a chain, a .each { }, a void method, a String type
        let src = "void f(cs) {\n  def s = ''\n  for (c in cs) {\n    if (!c) {\n      s << \"x $c\"\n    } else {\n      s << c << '\\n'\n    }\n  }\n  cs.each { s << it }\n  String t = \"a\"\n  t << 'b'\n  def u = 'a'\n  u = 'b'\n  u << 1\n  println s + t + u\n}\n";
        assert_eq!(rules(src, rule), vec![5, 7, 10, 12, 15]);
        let src = "def f(cs) {\n  def a = ''\n  def c = { a << 1 }\n  def b = ''\n  b = b << 1\n  b << 2\n  def d = new StringBuilder()\n  d << 1\n  def e = 'x'\n  cs.each { e -> e << 1; println e }\n  def g = 'x'\n  try { } catch (g2) { }\n  x << 1\n  def h = [], k\n  h << 1\n  def (m, n) = ['', '']\n  m << 1\n  StringBuilder p = ''\n  p << 1\n  def q = ''\n  q <<= 1\n  q << 2\n  def gs = \"${x}\"\n  gs << 1\n  def w = ''\n  w = \"$x\"\n  w << 1\n  def r = ''\n  r << 1\n}\n";
        assert_eq!(rules(src, rule), Vec::<usize>::new());
        // a field, a closure's or a method's result, a script's last statement (before its
        // methods and classes)
        let src = "class K {\n  String s = ''\n  void f() {\n    s << 1\n  }\n  String g() {\n    def t = ''\n    t << 1\n  }\n}\ndef u = ''\nu << 1\n";
        assert_eq!(rules(src, rule), Vec::<usize>::new());
        let src = "def u = ''\nu << 1 // result\n/* end */\nvoid f() { }\nclass K { }\n";
        assert_eq!(rules(src, rule), Vec::<usize>::new());
        // #230: a script's top-level statement that isn't its last; not a binding variable,
        // or a script method's own
        let src = "def s = ''\ns << 'x'\nString t = 'a'\nt << 'b'\nb = ''\nb << 1\nvoid f() { s << 1 }\nprintln s + t\n";
        assert_eq!(rules(src, rule), vec![2, 4]);
        assert_eq!(
            msgs(src, rule)[0],
            "`s` is a String: `<<` returns a new StringBuffer and leaves `s` unchanged, so the statement has no effect. To collect into `s`, make it a StringBuilder or write `s += ...`, and check what the code reading `s` expects"
        );
    }

    #[test]
    fn finally_blocks() {
        let src = "try { f() } finally {\n  return 1\n}\ntry { f() } finally {\n  throw new E()\n}\ntry { f() } finally {\n  assert x\n}\ntry { f() } finally {\n  xs.each { return it }\n  try { throw new E() } catch (e) { }\n  def g = { assert x }\n}\n";
        assert_eq!(rules(src, "ReturnFromFinallyBlock"), vec![2]);
        assert_eq!(rules(src, "ThrowExceptionFromFinallyBlock"), vec![5]);
        assert_eq!(rules(src, "AssertWithinFinallyBlock"), vec![8]);
        // once, for the innermost of nested ones
        let src = "try { f() } finally {\n  try { g() } finally {\n    if (a) { return 1 }\n    throw e\n    assert x\n  }\n  return 2\n}\n";
        assert_eq!(rules(src, "ReturnFromFinallyBlock"), vec![3, 7]);
        assert_eq!(rules(src, "ThrowExceptionFromFinallyBlock"), vec![4]);
        assert_eq!(rules(src, "AssertWithinFinallyBlock"), vec![5]);
    }

    #[test]
    fn empty_switch_and_initializers() {
        let src = "switch (x) { }\nswitch (x) {\n  // nothing yet\n}\nclass A {\n  static { }\n  { }\n  static { f() }\n  { g() }\n}\n";
        assert_eq!(rules(src, "EmptySwitchStatement"), vec![1]);
        assert_eq!(rules(src, "EmptyStaticInitializer"), vec![6]);
        assert_eq!(rules(src, "EmptyInstanceInitializer"), vec![7]);
    }

    #[test]
    fn set_values() {
        let src = "def a = [1, 2, 1] as Set\ndef b = ['a', \"a\"] as HashSet\ndef c = [1, '1', 1L, 1.0] as Set\ndef d = [1, 1] as List\ndef e = [x, x] as Set\ndef f = [\"${x}\", \"${x}\"] as Set\n";
        assert_eq!(rules(src, "DuplicateSetValue"), vec![1, 2]);
    }

    #[test]
    fn constant_conditions() {
        let src = "def a = true ? 1 : 2\ndef b = 'x' ?: 2\ndef c = [:] ? 1 : 2\ndef d = Boolean.TRUE ? 1 : 2\ndef e = x ? 1 : 2\ndef f = [*xs] ? 1 : 2\ndef g = \"${x}\" ?: 2\nassert true\nassert x\nassert null, 'm'\n";
        assert_eq!(rules(src, "ConstantTernaryExpression"), vec![1, 2, 3, 4]);
        assert_eq!(rules(src, "ConstantAssertExpression"), vec![8, 10]);
    }

    #[test]
    fn assert_with_the_value_as_message() {
        let src = "assert 'marge', x.person\nassert /* c */ \"a\", /* c */ f(1)\nassert 5, xs.size()\nassert 0, n\nassert 'a' : b.name\n";
        assert_eq!(rules(src, "AssertMessageAsCondition"), vec![1, 2, 3, 4, 5]);
        // no value to check, a text as message, or a condition that isn't constant
        let src = "assert 'a'\nassert 'todo', 'write this test'\nassert 1, \"at ${x}\"\nassert 'a', 'b' + c\nassert false, x.message\nassert true, x\nassert null, x\nassert \"${a}\", b\nassert a, b\nassert 'a' == b, c\nassert '', 'x' + 1\n";
        assert!(rules(src, "AssertMessageAsCondition").is_empty());
    }

    #[test]
    fn comparisons_of_constants() {
        let src = "if (1 == 2) { f() }\nx = 'a' < 'b'\ny = [1, [a: true]] != [2]\nz = x == 1\nw = [x] == [1]\nv = Boolean.FALSE != false\nu = \"${a}\" == 'a'\nt = [a: 1] <=> [a: 2]\ns = [1].equals([2])\nr = 'a'.compareTo('b')\nq = 'a'.equals(x)\n";
        assert_eq!(
            rules(src, "ComparisonOfTwoConstants"),
            vec![1, 2, 3, 6, 8, 9, 10]
        );
    }

    #[test]
    fn unintended_regex_patterns() {
        let src = "a = s.split('.')\nb = s.split(\"|\", 2)\nc = s.replaceAll('.', '-')\nd = s.replaceFirst('|', '')\ne = s.split('\\\\.')\nf = s.split(/./)\ng = s.replaceAll('.', ' ')\nh = s.replaceAll('.', '=')\ni = s.replaceFirst('.') { it.toUpperCase() }\nj = s.tokenize('.')\nk = s.replace('.', '-')\nl = s.split(',')\nm = s.replaceAll('|', ' ')\nn = s.replaceAll('.', sep)\no = Pattern.compile(',').split('.')\np = Splitter.on(',').split('|')\nq = s.replaceAll('.', 'X')\nr = s.replaceAll('.', '_')\nt = s.replaceAll('.', '')\n";
        assert_eq!(
            rules(src, "UnintendedRegexPattern"),
            vec![1, 2, 3, 4, 13, 18, 19]
        );
    }

    #[test]
    fn comparison_with_self_by_a_call() {
        let src = "a = x.equals(x)\nb = x.compareTo(x)\nc = x.equals(y)\nd = f().equals(f())\ne = x.y.equals(x.y)\ng = x.is(x)\nh = x.equals(x, x)\ni = Book.where { x.equals(x) }\nj = equals(x)\n";
        let of = |src: &str| crate::lint::themes::tests::lines(src, "ComparisonWithSelf");
        assert_eq!(of(src), vec![1, 2]);
    }

    /// `@Grab(...) import a.B` and a later `import a.B` are the same import.
    #[test]
    fn an_annotated_import_twice() {
        let of = |src: &str| crate::lint::themes::tests::lines(src, "DuplicateImport");
        assert_eq!(
            of("@Grab('a:b:1') import a.*\nimport static a.B.*\nimport a.*\nimport a.*\n"),
            vec![3, 4]
        );
        assert_eq!(
            of("import a.*\n@Grab('a:b:1') import a.*\n@Grab('c:d:1') import a.*\n"),
            vec![] as Vec<usize>
        );
        assert_eq!(
            of(
                "@Grab('a:b:1') import a.*\n@Grab( 'a:b:1' ) import b.*\n@Grab('a:b:1') import a.*\n"
            ),
            vec![3]
        );
    }

    #[test]
    fn contradictory_comparisons() {
        let src = "if (m != 'heat' || m != 'cool') { f() }\nif (a.t == 1 && a.t == 0xFF) { f() }\nif (x != null || x != '') { f() }\nif (ok && (x == 1 && x == 2)) { f() }\nif (m != 'heat' && m != 'cool') { f() }\nif (x == 1 || x == 2) { f() }\nif (x != 1 || x != '1') { f() }\nif (x == 1 && x == 1L) { f() }\nif (x == 1 && x == 1.0) { f() }\nif (n() != 1 || n() != 2) { f() }\nif (x != 1 || y != 2) { f() }\nif (x != 1 || b || 3 != x) { f() }\n";
        assert_eq!(rules(src, "ContradictoryComparison"), vec![1, 2, 3, 4, 12]);
        let src =
            "if (x == 1 && (x = 2) && x == 2) { f() }\nif (x == 1 && x++ && x == 2) { f() }\n";
        assert!(rules(src, "ContradictoryComparison").is_empty());
    }

    #[test]
    fn impossible_size_checks() {
        let src = "if (xs.size() >= 0) { f() }\nif (s.length() < 0) { f() }\nwhile (0 <= xs.size()) { f() }\nif (0 > xs.size()) { f() }\nif (xs.size() >= 0 && xs.size() <= 2) { f() }\nif (xs.size() < 0 || ok) { f() }\nif (xs.size() > 0) { f() }\nif (xs.size >= 0) { f() }\nif (xs.size(1) >= 0) { f() }\nif (ok && (xs.size() >= 0 || ok)) { f() }\nr = !(xs.size() < 0) ? 1 : 2\nassert xs.size() >= 0\ndef b = xs.size() >= 0\nassertTrue(xs.size() >= 0)\nif (f(xs.size() >= 0)) { f() }\ndo { f() } while (xs.size() >= 0)\nif (!(xs.size() < 0) && ok) { f() }\nif (!(xs.size() >= 0) || ok) { f() }\nif ((xs.size() >= 0) == flag) { f() }\nif (xs.size() >= 0L) { f() }\nif (!(xs.size() < 0) || ok) { f() }\n";
        assert_eq!(
            rules(src, "ImpossibleSizeCheck"),
            vec![1, 2, 3, 4, 11, 16, 20, 21]
        );
    }

    #[test]
    fn case_converted_comparisons() {
        let src = "a = m.toLowerCase() == 'Automatic'\nb = 'abc' != s.toUpperCase()\nc = s.toLowerCase(Locale.ROOT).equals('X')\nd = m.toLowerCase() == 'automatic'\ne = s.toLowerCase() == 'Run'.toLowerCase()\nf = s.toUpperCase() == 'ABC_1'\ng = s.toLowerCase() == \"${X}\"\nh = s.toLowerCase() == 'caf\\u00C9'\n";
        assert_eq!(rules(src, "CaseConvertedComparison"), vec![1, 2, 3]);
    }

    #[test]
    fn env_boolean_comparisons() {
        let src = "if (env.IS_RELEASE == true) { f() }\nif (false != env.DRY) { f() }\nif (env.IS_RELEASE == 'true') { f() }\nif (params.X == true) { f() }\n";
        assert_eq!(rules(src, "JenkinsEnvBooleanComparison"), vec![1, 2]);
        let own = "def check(env) { env.ok == true }\n";
        assert!(rules(own, "JenkinsEnvBooleanComparison").is_empty());
        for own in [
            "def env = [ok: true]\nassert env.ok == true\n",
            "for (env in envs) { if (env.ok == true) f() }\n",
            "for (Map env : envs) { if (env.ok == true) f() }\n",
            "try { } catch (Exception env) { if (env.ok == true) f() }\n",
            "xs.each { env -> if (env.ok == true) f() }\n",
            "xs.each { Map env -> if (env.ok == true) f() }\n",
            "env = [ok: true]\nassert env.ok == true\n",
            "Map env = [ok: true]\nassert env.ok == true\n",
            "Map a = f(), env = g()\nassert env.ok == true\n",
        ] {
            assert!(
                rules(own, "JenkinsEnvBooleanComparison").is_empty(),
                "{own}"
            );
        }
    }

    #[test]
    fn local_variable_called() {
        let src = "release {
    def keyAlias = System.getenv('A')
    def (a, b) = [1, 2]
    def keyPassword = props['x'] ?: System.getenv('X')
    String storePassword = props.x
    def filters = (project.findProperty('filters') ?: 'arm64')
    def other = props.other
    def text = \"v$a\", last = other
    if (keyAlias) {
        keyAlias keyAlias //!
        keyAlias(keyAlias) //!
        keyAlias 'x' //!
        keyAlias { it }
        keyPassword keyPassword //!
        storePassword storePassword //!
        filters(*filters) //!
        other other //!
        text(1) //!
        this.keyAlias keyAlias
        delegate.keyAlias(keyAlias)
        keyAlias = other
        other 'x'
        last 'x'
        a a
        storeFile file(keyAlias)
        keyAlias
    }
}
";
        let expected: Vec<usize> = (src.lines().enumerate())
            .filter(|(_, l)| l.ends_with("//!"))
            .map(|(i, _)| i + 1)
            .collect();
        // assigned again, `keyAlias` may hold a closure: only the calls with itself stay
        let sure = |l: &usize| *l != 12;
        let kept: Vec<usize> = expected.iter().copied().filter(sure).collect();
        assert_eq!(rules(src, "LocalVariableCalled"), kept);
        let once = src.replace("        keyAlias = other\n", "\n");
        assert_eq!(rules(&once, "LocalVariableCalled"), expected);
        for fine in [
            "def f = { it }\nf 1\nf(f)\n",
            "def f = (x) -> x\nf(f)\n",
            "def f = this.&g\nf(f)\n",
            "Closure f = make()\nf(f)\n",
            "def name = name('x')\n",
            "String name = name('x')\n",
            "String name = 'a'\ndef m() { name('x') }\n",
            "def name = 'a'\nxs.each { name -> name(name) }\n",
            "def f() {\n    name('x')\n    def name = 'a'\n}\n",
            "def name = null\nname = { it }\nname('x')\n",
            "def name = 'a'\nx.name('b')\nx.name name\nnew name(name)\n",
            "if (a) { def name = 'x' }\nname name\n",
            "def name = 'x'\nname\n",
            "def name = 'x'\nname()\n",
            "def i = 1, j = 2\ndef s = \"<${i; j}>\"\n",
            "import static org.hamcrest.CoreMatchers.*\ndef x = 42\nx equalTo(42)\n",
            "def pets = []\nwhere { pets { age > 5 } }\n",
            "def f = A::new\nf(f)\n",
        ] {
            assert!(rules(fine, "LocalVariableCalled").is_empty(), "{fine}");
        }
    }

    #[test]
    fn string_format_arguments() {
        let src = "a = String.format('%s and %s', x, y, z)\nb = String.format(\"done\", n)\nc = String.format('%s %d', x)\nd = String.format('%s %d', x, 1)\ne = String.format('%1$s %1$s', x)\nf = String.format('%d%% at %n%s', x, y)\ng = String.format(Locale.ROOT, '%s', x, y)\nh = String.format(pattern, x)\ni = String.format('%s %s', *xs)\nj = String.format('%tY-%tm', d, d)\nk = String.format('%s %s', 1)\n";
        assert_eq!(rules(src, "StringFormatArguments"), vec![1, 2, 7, 11]);
        assert_eq!(
            rules(
                "a = String.format('Locale %s %s', 1)\n",
                "StringFormatArguments"
            ),
            vec![1]
        );
    }

    #[test]
    fn modified_while_iterating() {
        let src = "for (x in xs) { xs.remove(x) }\nxs.each { xs.add(it) }\nm.each { k, v -> if (v) { m.remove(k) } }\nfor (x in xs) { if (x) { xs.remove(x); break } }\nfor (x in xs) { ys.remove(x) }\nfor (x in xs.clone()) { xs.remove(x) }\nxs.each { if (it) { xs << it } }\nfor (x in xs) { def xs = [x]; xs.add(1) }\nfor (x in a.b) { a.b.clear() }\n";
        assert_eq!(rules(src, "ModifiedWhileIterating"), vec![1, 2, 3, 7, 9]);
        let src = "def xs = new CopyOnWriteArrayList()\nfor (x in xs) { xs.remove(x) }\n";
        assert!(rules(src, "ModifiedWhileIterating").is_empty());
        // #473: Jenkins' own lists
        for src in [
            "def p = AgentProtocol.all()\np.each { x -> p.remove(x) }\n",
            "def f = { l -> l.each { l.remove(it) } }\nf(j.getExtensionList(RootAction))\n",
            "for (p in f.properties) { if (p) { f.properties.remove(p) } }\n",
            "j.getAllItems(AbstractFolder).each { f ->\n  def ps = f.getProperties()\n  for (p in ps) { ps.remove(p.descriptor) }\n}\n",
        ] {
            assert!(rules(src, "ModifiedWhileIterating").is_empty(), "{src}");
        }
        let src = "f.healthMetrics.each { f.healthMetrics.remove(it) }\nf.metrics.each { f.metrics.remove(it) }\n";
        assert_eq!(rules(src, "ModifiedWhileIterating"), vec![2]);
        // ended after the block with the change, unless a jump skips that
        let src = "for (x in xs) { if (x) { if (y) { xs.remove(x) }\nreturn x } }\nfor (x in xs) { if (x) { xs.remove(x); continue }\nreturn x }\nxs.each { if (it) { xs.remove(it) }\nthrow new E() }\nxs.each { if (it) { xs.remove(it); return }\nthrow new E() }\nfor (x in xs) { if (x) { xs.remove(x) }\nf(x) }\nxs.each { if (it) { xs.remove(it) }\nreturn it }\n";
        assert_eq!(rules(src, "ModifiedWhileIterating"), vec![3, 7, 9, 11]);
        // a variable of the walk with the same name
        let src = "for (x in xs) { List xs = [x]; xs.add(1) }\nfor (x in xs) { int a = 1, xs = f(); xs.add(1) }\nfor (x in xs) { List ys = []; xs.add(1) }\n";
        assert_eq!(rules(src, "ModifiedWhileIterating"), vec![3]);
        // ended walks, closures run later, and nested walks reporting themselves
        let src = "for (x in xs) { if (x) { xs.remove(x); changed = true; break } }\nfor (x in xs) { xs.remove(x); log.info(x); return x }\nxs.each { x -> def later = { xs.clear() } }\nfor (x in xs) { def r = { xs.remove(x) } }\nxs.each { x -> button.onClick { xs.remove(x) } }\nxs.each { if (it) { xs.remove(it); return } }\nfor (x in xs) { for (y in ys) { if (y) { xs.remove(x); break } } }\nfor (x in xs) { xs.each { y -> xs.remove(y) } }\nfor (x in xs) { ys.collect { xs.add(it) } }\nxs.each { if (it) { xs.remove(it); throw new E() } }\n";
        assert_eq!(rules(src, "ModifiedWhileIterating"), vec![6, 7, 8, 9]);
        // an Iterator removes what it gave last
        let src = "Iterator i = xs.iterator()\ni.each { if (it) { i.remove() } }\ni.each { i.remove(it) }\n";
        assert_eq!(rules(src, "ModifiedWhileIterating"), vec![3]);
        // the entry of a Map is no key, but what the loop is at may be an element too
        for (src, step) in [
            ("m.each { m.remove(it) }\n", Some("it")),
            ("m.each({ m.remove(it) })\n", Some("it")),
            ("m.each { e -> m.remove(e) }\n", Some("e")),
            ("for (e in m) { m.remove(e) }\n", Some("e")),
            ("for (Object e : m) { m.remove(e) }\n", Some("e")),
            ("m.each { m.remove(it.key) }\n", None),
            ("m.each { k, v -> m.remove(k) }\n", None),
            ("m.each { e -> m.remove(it) }\n", None),
            ("m.each { m.add(it) }\n", None),
        ] {
            let found = msgs(src, "ModifiedWhileIterating");
            assert_eq!(found.len(), 1, "{src}");
            let map = step.map(|x| {
                format!(
                    "(if `m` is a Map, `{x}` is an entry and not a key, and nothing is removed); "
                )
            });
            assert!(
                map.map_or(!found[0].contains("Map"), |m| found[0].contains(&m)),
                "{src}{found:?}"
            );
        }
    }

    #[test]
    fn duplicate_conditions() {
        let src = "if (a == 1) { f() } else if (a == 2) { g() } else if (a == 1) { h() }\nif (ok) { f() } else if (ok) { g() }\nif (s == 'a b') { f() } else if (s == 'ab') { g() }\nif (a) { f() } else { if (a) { g() } }\nif (x  ==  1) { f() } else if (x == 1 /* again */) { g() }\n";
        assert_eq!(rules(src, "DuplicateCondition"), vec![1, 2, 5]);
        let src = "if (it.next() == 'a') { f() } else if (it.next() == 'a') { g() }\nif (q.poll() != null) { f() } else if (q.poll() != null) { g() }\nif (i++ < 3) { f() } else if (i++ < 3) { g() }\nif (m.find()) { f() } else if (m.find()) { g() }\n";
        assert_eq!(rules(src, "DuplicateCondition"), vec![4]);
        // #309: a condition between them changes the answer; one after them doesn't
        let src = "if (x) { f() } else if ((x = y()) && q) { g() } else if (x) { h() }\nif (x) { f() } else if (x) { g() } else if ((x = y())) { h() }\n";
        assert_eq!(rules(src, "DuplicateCondition"), vec![2]);
        let deep = format!(
            "if (a == {}x{}) {{ f() }}\n",
            "(".repeat(50_000),
            ")".repeat(50_000)
        );
        let _ = lint(&deep);
    }

    #[test]
    fn null_and_oddness_checks() {
        let src = "if (x != null || x.size() > 0) { f() }\nif (x == null && x.a) { f() }\nif (r == null && !r.id) { f() }\nif (x != null && x.size() > 0) { f() }\nif (x == null || x.a) { f() }\nif (x != null || y.a) { f() }\nif (x != null || x?.a) { f() }\nif (this.a != null || this.a.b) { f() }\n";
        assert_eq!(rules(src, "BrokenNullCheck"), vec![1, 2, 3, 8]);
        let src = "if (x % 2 == 1) { f() }\nif (1 == f() % 2) { f() }\nif (x % 2 != 0) { f() }\nif (x % 2 == 0) { f() }\nif (x % 3 == 1) { f() }\nif (s.size() % 2 == 1) { f() }\nif (1 == (s.length() % 2)) { f() }\nif (a.length % 2 == 1) { f() }\nif (a.size % 2 == 1) { f() }\nif (a.size(b) % 2 == 1) { f() }\n";
        assert_eq!(rules(src, "BrokenOddnessCheck"), vec![1, 2, 9, 10]);
    }

    #[test]
    fn remove_all_on_self() {
        let src = "a.removeAll(a)\nthis.a.removeAll(this.a)\na.removeAll(b)\nf().removeAll(f())\n";
        assert_eq!(rules(src, "RemoveAllOnSelf"), vec![1, 2]);
    }

    #[test]
    fn equals_and_hash_code() {
        let src = "class A {\n  boolean equals(Object o) { true }\n}\nclass B {\n  int hashCode() { 1 }\n}\nclass C {\n  boolean equals(o) { true }\n  int hashCode() { 1 }\n}\n@EqualsAndHashCode\nclass D {\n  boolean equals(Object o) { true }\n}\nclass E {\n  boolean equals(String s) { true }\n  static int hashCode() { 1 }\n}\nclass F extends A {\n  boolean equals(Object o) { true }\n}\n";
        assert_eq!(rules(src, "EqualsAndHashCode"), vec![1]);
        assert_eq!(rules(src, "EqualsOverloaded"), vec![16]);
        // #212: an @Override of a base class's typed equals is not an overload by mistake
        let src = "class A extends B {\n  @Override\n  protected boolean equals(Jwk o) { true }\n  @java.lang.Override boolean equals(A o) { true }\n  @Deprecated boolean equals(C o) { true }\n}\n";
        assert_eq!(rules(src, "EqualsOverloaded"), vec![5]);
        // hoist-core's Filter: equals(Object) delegates to a typed overload, abstract in the
        // base; a superclass in another file can't be seen, so Lone stays reported
        let src = "abstract class Filter {\n  abstract boolean equals(Filter o)\n  boolean equals(Object o) { o instanceof Filter && equals((Filter) o) }\n}\nclass Field extends Filter {\n  boolean equals(Filter o) { true }\n  int hashCode() { 1 }\n}\nclass Other {\n  boolean equals(Other o) { true }\n  boolean equals(Object o) { o instanceof Other && equals((Other) o) }\n  int hashCode() { 1 }\n}\nclass Lone extends Remote {\n  boolean equals(Lone o) { true }\n}\nabstract class Base {\n  int x\n  abstract int size()\n  boolean equals(Object o) { o.x == x }\n}\n";
        assert_eq!(rules(src, "EqualsOverloaded"), vec![15]);
        assert_eq!(rules(src, "EqualsAndHashCode"), vec![17]);
        // an equals never broader than identity keeps the contract with Object.hashCode
        // (grails-core's VersionComparator and NullSafeNavigator)
        let src = "class A {\n  boolean equals(obj) { false }\n}\nclass B {\n  boolean equals(Object to) {\n    return to == null || DefaultGroovyMethods.is(this, to)\n  }\n}\nclass C {\n  boolean equals(Object o) { this.is(o) }\n}\nclass D {\n  boolean equals(Object o) { true }\n}\nclass E {\n  boolean equals(Object o) { o == null || o.x == 1 }\n}\n";
        assert_eq!(rules(src, "EqualsAndHashCode"), vec![12, 15]);
    }

    #[test]
    fn object_methods() {
        let src = "class A {\n  boolean equal(Object o) { true }\n  boolean equal(int o) { true }\n  boolean equaLS(o) { true }\n  int hashcode() { 1 }\n  int hashcode(int v) { 1 }\n  String toSTring() { '' }\n  String tostring(int v) { '' }\n  boolean equals(Object o, int x) { true }\n  boolean equals() { true }\n  static boolean equals(a, b) { true }\n}\n";
        assert_eq!(
            rules(src, "ObjectOverrideMisspelledMethodName"),
            vec![2, 4, 5, 7]
        );
        assert_eq!(rules(src, "EqualsOverloaded"), vec![] as Vec<usize>);
        // the grammar reads a method with modifiers and no return type as a constructor
        let src = "class A {\n  private tostring() { '' }\n  A() { }\n}\n";
        assert_eq!(rules(src, "ObjectOverrideMisspelledMethodName"), vec![2]);
    }

    #[test]
    fn to_string_returns_null() {
        let src = "class A {\n  String toString() {\n    if (x) {\n      return 'a'\n    }\n    return null\n  }\n}\nclass B {\n  String toString() {\n    f()\n    null\n  }\n}\nclass C {\n  String toString() { }\n}\nclass D {\n  String toString() { xs.find { return null } ?: 'd' }\n  String toString(int i) { null }\n}\n";
        assert_eq!(rules(src, "ToStringReturnsNull"), vec![6, 12, 16]);
    }

    #[test]
    fn throws() {
        let src = "throw RuntimeException('x')\nthrow new RuntimeException('x')\nthrow runtimeException()\nthrow Fault()\nthrow a.BadException()\nthrow IOException\nthrow e\n";
        assert_eq!(rules(src, "MissingNewInThrowStatement"), vec![1, 4, 6]);
        let src = "void f() {\n  try { g() } catch (e) { new IllegalStateException(e) }\n}\ndef h() {\n  try { g() } catch (e) {\n    new IllegalStateException(e)\n  }\n}\nvoid k() {\n  try { g() } catch (e) {\n    throw new IllegalStateException(e)\n  }\n  try { g() } catch (e) {\n    new IllegalStateException(e)\n  }\n  done()\n}\nx = { try { g() } catch (e) { new MyException() } }\n";
        assert_eq!(rules(src, "ExceptionNotThrown"), vec![2, 14]);
    }

    // The cases below for the rules from CodeNarc's basic, unnecessary and naming rulesets are
    // ported from CodeNarc's own tests (org.codenarc.rule.basic.*RuleTest and so on,
    // Copyright Chris Mair and the CodeNarc contributors, Apache License 2.0).

    fn msgs(src: &str, rule: &str) -> Vec<String> {
        lint(src)
            .expect("parses")
            .into_iter()
            .filter(|v| v.rule == rule)
            .map(|v| v.message)
            .collect()
    }

    #[test]
    fn big_decimal_instantiation() {
        let src = "class MyClass {\n  def b1 = new BigDecimal(123.45)\n  def b2 = new java.math.BigDecimal(0.26789d)\n  def b3 = new BigDecimal(123.45, MathContext.UNLIMITED)\n  def c = { def b4 = new BigDecimal(12.0001) }\n}\ndef b5 = new BigDecimal(12345678.987654321d)\ndef b6 = new BigDecimal(1e3)\n";
        assert_eq!(
            rules(src, "BigDecimalInstantiation"),
            vec![2, 3, 4, 5, 7, 8]
        );
        let ok = "def a = new BigDecimal(BigInteger.ONE)\ndef b = new BigDecimal(BigInteger.TEN, 3)\ndef c = new BigDecimal('123.45' as char[])\ndef d = new BigDecimal(99)\ndef e = new BigDecimal(12345, MathContext.UNLIMITED)\ndef f = new BigDecimal(99L)\ndef g = new BigDecimal(L, MathContext.UNLIMITED)\ndef h = new BigDecimal('12345.67')\ndef i = new BigDecimal(xyz)\ndef j = new BigDecimal(1.5f)\ndef k = new BigInteger(1.5)\n";
        assert!(rules(ok, "BigDecimalInstantiation").is_empty());
        assert_eq!(
            msgs("x = new BigDecimal(12.0001)\n", "BigDecimalInstantiation")[0],
            "Call to new BigDecimal(12.0001) uses the double constructor and should probably be replaced with new BigDecimal(\"12.0001\")"
        );
    }

    #[test]
    fn bitwise_operator_in_conditional() {
        let ok = "def temp = (3 | 6)\nif (temp == 7) { return true }\nif (a || b) { return true }\nwhile (temp == 7) { }\nif (!(a & b)) { }\nif (f(a | b)) { }\nfor (; a | b;) { }\nif ((flags & MASK) != 0) { }\nif (a && (flags & MASK) == MASK) { }\nif (flags & 0x01) { }\nif (1 & flags) { }\n(a >> 2) & 1 ? b : c\n";
        assert!(rules(ok, "BitwiseOperatorInConditional").is_empty());
        let src = "if (a|b) { return true }\nif (a|b||a) { return true }\nif ((a|b)||(a||b)) { }\nif ((a||b)||(a|b)) { }\nif ((a||b)||a && b || b || (a|b)) { }\nwhile (a|b) { }\na|b ? true : false\na|b ?: false\nif (a&b) { }\nif (flags & MASK) { }\nif (a | b && c & d) { }\n";
        assert_eq!(
            rules(src, "BitwiseOperatorInConditional"),
            vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 11]
        );
    }

    #[test]
    fn groovy24_empty_element() {
        let ok = "foo(a, b)\ndef l = [a, b,]\ndef m = [a: 1, b: 2]\n";
        assert!(rules(ok, "Groovy24EmptyElement").is_empty());
        let src = "foo(a,,b)\ndef l = [\"off\", , \"heat\"]\ndef m = [a: 1,, b: 2]\nfoo(a,,, b)\nfoo(a, /* x */ , b)\n";
        assert_eq!(rules(src, "Groovy24EmptyElement"), vec![1, 2, 3, 4, 4, 5]);
        assert!(msgs("foo(a,,b)\n", "Groovy24EmptyElement")[0].starts_with("An empty argument"));
        assert!(
            msgs("def m = [a: 1,, b: 2]\n", "Groovy24EmptyElement")[0]
                .starts_with("An empty map entry")
        );
    }

    #[test]
    fn double_negative() {
        assert!(rules("!true\ndef x = !a.b\n", "DoubleNegative").is_empty());
        let src = "def x = !!true\ndef y = !(!true)\n";
        assert_eq!(rules(src, "DoubleNegative"), vec![1, 2]);
    }

    #[test]
    fn empty_synchronized_statement() {
        let src = "class MyClass {\n  def myClosure = {\n    synchronized(lock) {\n    }\n  }\n}\nsynchronized(lock) {\n  // waits for the writer\n}\nsynchronized(lock) {\n  println 'x'\n}\n";
        // a comment counts as content, as for the other Empty* rules
        assert_eq!(rules(src, "EmptySynchronizedStatement"), vec![3]);
    }

    #[test]
    fn for_loop_should_be_while_loop() {
        let ok = "while (1 > 2)\n  println 'never'\nfor (i in [1, 2])\n  println i\nfor (child in this.children) { }\nfor (int i = 0; i < 5;)\n  println i++\nfor (; i < 5; i++)\n  println i\nfor (Plan p : plans) { }\nfor (;;) { break }\n";
        assert!(rules(ok, "ForLoopShouldBeWhileLoop").is_empty());
        assert_eq!(
            rules(
                "int i = 0\nfor (; i < 5;)\n  println i++\n",
                "ForLoopShouldBeWhileLoop"
            ),
            vec![2]
        );
    }

    #[test]
    fn integer_get_integer() {
        let ok = "Integer.getInteger()\nInteger.getInteger(value, radix, locale)\nInteger.parseInt(value)\nfoo.getInteger(value)\n";
        assert!(rules(ok, "IntegerGetInteger").is_empty());
        let src = "Integer.getInteger(value)\nInteger.getInteger(value, radix)\n";
        assert_eq!(rules(src, "IntegerGetInteger"), vec![1, 2]);
    }

    #[test]
    fn random_double_coerced_to_zero() {
        let ok = "class MyClass {\n  def a = (double) Math.random()\n  def b = (Double) Math.random()\n  double c = Math.random()\n  Double d = Math.random()\n  def e = (Math.random()) as double\n  def f = (Math.random()) as Double\n  def g = Math.random()\n}\nDouble intMethod() {\n  if (foo) return Math.random()\n}\ndouble integerMethod() {\n  if (foo) return Math.random()\n}\ndef defMethod() {\n  if (foo) return Math.random()\n}\nint h() {\n  [1].collect { return Math.random() }\n}\nlong local = Math.random()\n";
        assert!(rules(ok, "RandomDoubleCoercedToZero").is_empty());
        let src = "class MyClass {\n  def a = (long) Math.random()\n  def b = (Long) Math.random()\n  long c = Math.random()\n  Long d = Math.random()\n  def e = (Math.random()) as long\n  def f = (Math.random()) as Long\n  def g = (int) Math.random()\n  def h = (Integer) Math.random()\n  int i = Math.random()\n  Integer j = Math.random()\n  def k = (Math.random()) as int\n}\nlong longMethod() {\n  if (foo) return Math.random()\n}\nLong longMethod2() {\n  return ((foo) ?: Math.random())\n}\nint intMethod() {\n  return foo ? 1 : Math.random()\n}\n";
        assert_eq!(
            rules(src, "RandomDoubleCoercedToZero"),
            vec![2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 18, 21]
        );
        let v = msgs(
            "class A {\n  long c = Math.random()\n  int f() { return Math.random() }\n}\n",
            "RandomDoubleCoercedToZero",
        );
        assert_eq!(
            v[0],
            "Assigning the result of Math.random() to a long always results in 0"
        );
        assert_eq!(
            v[1],
            "Returning the result of Math.random() from an int-returning method always returns 0"
        );
    }

    #[test]
    fn unnecessary_instance_of_check() {
        let ok = "if (!(variable instanceof String)) { }\ndef x = !(variable instanceof String)\ndef y = variable instanceof String\n";
        assert!(rules(ok, "UnnecessaryInstanceOfCheck").is_empty());
        let src = "def x = !variable instanceof String\ndef y = !variable instanceof Boolean\nif (!var instanceof Integer) { }\n";
        assert_eq!(rules(src, "UnnecessaryInstanceOfCheck"), vec![1, 2, 3]);
        let v = msgs(src, "UnnecessaryInstanceOfCheck");
        assert_eq!(v[0], "The result of '!variable' will never be a String");
        assert_eq!(v[1], "The result of '!variable' will always be a Boolean");
    }

    /// #230: `!x in xs` is `(!x) in xs` in Groovy 2.4, 3 and 4.
    #[test]
    fn negated_in_check() {
        let rule = "NegatedInCheck";
        let ok = "if (!(name in xs)) { }\ndef a = name !in xs\ndef b = !name\ndef c = (!name) in [true]\ndef d = !(a.b in xs) && !c\nfor (x in xs) { }\n";
        assert!(rules(ok, rule).is_empty());
        let src = "def a = !name in ['a', 'b']\nif (!x.simpleName in ['JpaSession']) { }\nassert !f(x) !in xs\n";
        assert_eq!(rules(src, rule), vec![1, 2, 3]);
        let v = msgs(src, rule);
        assert_eq!(
            v[0],
            "`!` applies to `name` alone, so this asks whether the boolean `!name` is a member; write `!(name in ...)`"
        );
        assert!(v[2].ends_with("write `!(f(x) !in ...)`"), "{}", v[2]);
    }

    #[test]
    fn unnecessary_mod_one() {
        let ok = "if (exp & 1) { }\nif (exp % 2) { }\nif (x % 1 != 0) { }\ny = (x % 1) * 60\nx = 1.5 % 1\nx = (y as double) % 1\n";
        assert!(rules(ok, "UnnecessaryModOne").is_empty());
        let src =
            "if (a.size() % 1) { }\nif (((int) y) % 1) { }\nx = (y as Long) % 1L\nx = 3 % 1\n";
        assert_eq!(rules(src, "UnnecessaryModOne"), vec![1, 2, 3, 4]);
        assert_eq!(
            msgs("x = a.size() % 1\n", "UnnecessaryModOne")[0],
            "a.size() % 1 is zero for every whole number. Did you mean (a.size() & 1) or (a.size() % 2)"
        );
    }

    #[test]
    fn class_name_same_as_filename() {
        use std::path::Path;
        let at = |name: &str, src: &str| -> Vec<usize> {
            crate::lint::lint_file(Path::new(name), src)
                .unwrap()
                .into_iter()
                .filter(|v| v.rule == "ClassNameSameAsFilename")
                .map(|v| v.line)
                .collect()
        };
        let none: Vec<usize> = vec![];
        assert_eq!(
            at(
                "SameAsFilename.groovy",
                "class SameAsFilename {\n  static class Foo {}\n}\n"
            ),
            none
        );
        assert_eq!(at("", "class Ignore { }\n"), none);
        assert_eq!(
            at(
                "SameAsFilename.groovy",
                "class SameAsFilename {}\nenum NotSameAsFilename {}\n"
            ),
            none
        );
        assert_eq!(
            at("SameAsFilename.groovy", "println 'Hello world!'\n"),
            none
        );
        assert_eq!(
            at(
                "SameAsFilename.groovy",
                "package a\nimport b.C\n\nclass NotSameAsFilename {}\n"
            ),
            vec![4]
        );
        assert_eq!(
            at("SameAsFilename.groovy", "\nenum NotSameAsFilename {}\n"),
            vec![2]
        );
        assert_eq!(
            at(
                "SameAsFilename.groovy",
                "\ninterface NotSameAsFilename {}\n"
            ),
            vec![2]
        );
        assert_eq!(
            at(
                "SameAsFilename.groovy",
                "class NotSameAsFilename {\n  enum Foo {}\n  class Baz {}\n}\n"
            ),
            vec![1]
        );
        // a script with a class in it is a script
        assert_eq!(
            at("SameAsFilename.groovy", "class A {}\nprintln new A()\n"),
            none
        );
        let v = crate::lint::lint_file(Path::new("src/X.groovy"), "class Y {}\n").unwrap();
        assert_eq!(
            v[0].message,
            "Class `Y` is the only class in `X.groovy`. In such a case the file and the class should have the same name."
        );
    }

    #[test]
    fn classes_and_parameters_are_read_once() {
        let run = |src: String| {
            std::hint::black_box(lint(&src).expect("parses"));
        };
        // EqualsOverloaded: the body of a class comes after its annotations, and a superclass
        // is asked for each class that extends it
        let equals = "boolean equals(A a) { true }\n";
        let own = |n: usize| {
            let marks = "@B\n".repeat(n);
            run(format!("{marks}class A {{\n{}}}\n", equals.repeat(n)));
        };
        crate::scaling::assert_scales_up_to("equals of a class", own, 125, 2_000, 4, 8);
        let above = |n: usize| {
            let classes = format!("class B extends A {{ {equals} }}\n").repeat(n);
            run(format!("{}class A {{ }}\n{classes}", "@B\n".repeat(n)));
        };
        crate::scaling::assert_scales_up_to("equals of a superclass", above, 125, 2_000, 4, 8);
        // StringLeftShiftDiscarded: a parameter of the closure shadows a String around it
        let shifts = |n: usize| {
            let names: Vec<String> = (0..n).map(|i| format!("a{i}")).collect();
            let all = "b << 'c'\n".repeat(n);
            run(format!("x {{ {} ->\n{all}}}\n", names.join(", ")));
        };
        crate::scaling::assert_scales_up_to("parameters", shifts, 125, 2_000, 4, 8);
    }
}
