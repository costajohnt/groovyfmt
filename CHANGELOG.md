# Changelog

## Unreleased

### Fixed

- JUnitLostTest no longer reports a test below a commented-out annotation, as in `// @Test`: someone turned it off.

## 0.42.0 (2027-01-01)

### Added

- LocalVariableCalled, on by default: `keyAlias keyAlias` after `def keyAlias = System.getenv('KEY_ALIAS')`, as in the signing block of an Android build, calls the variable and not the setting, and the build fails with `No signature of method: java.lang.String.call()`. A run that passed before can fail with this version if it reports something.

## 0.41.0 (2027-01-01)

### Added

- SpockNestedBlock, on by default: a feature method with its `expect:` inside a loop, an `if` or a closure isn't a feature to Spock, which never runs it. A run that passed before can fail with this version if it reports something.

### Changed

- SpockUnassertedCondition also reports calls such as `c.isDigit()` in a loop, and the conditions below a `then:` or `expect:` that is itself inside a loop.

### Fixed

- Syntax errors in `.groovyfmt.toml` now include the line number.

## 0.40.0 (2026-12-31)

### Added

- DateFormatWeekYear, on by default: `YYYY` in a date pattern is the year of the week, so `new Date().format('YYYY-MM-dd')` gives 2027-12-29 on 2026-12-29 in the US. A run that passed before can fail with this version if it reports something.

### Fixed

- ParameterAssignmentInFilterClosure also reports `find { it.name = other.name && it.type == other.type }`, where the same property is on both sides of the `=`.
- Fewer false alarms from four rules that are off by default. UnnecessaryBooleanExpression leaves `f(!null as Type)` alone, a Spock argument; UnnecessarySelfAssignment `state.x = state.x`, which saves state on Hubitat; UnusedObject a `new` in a `try` with a `catch`; AssignCollectionSort and AssignCollectionUnique a `sort` or `unique` that isn't Groovy's.

## 0.39.0 (2026-12-31)

### Added

- The Jenkins rules report more of what a Jenkins controller rejects: an empty `script` or `expression` block, an option that `docker`, `dockerfile` or `node` doesn't have or that has no value or two, `parallel branches` in `steps`, a method call on an object, a block or a step such as `node` as an argument in `options`, `triggers` and `parameters`, an option with a block, anything but `lib('name')` in `libraries`, `"${name}" 'x'` in `steps`, a computed argument name, a whole number too big for a `long`, `A = -B` in `environment`, and a `pipeline { }` in the block of any step.

### Changed

- Eight rules that are off by default no longer report code that is fine. CodeNarc reports it.
  - FactoryMethodName: a name in quotes, such as the Spock feature `def "build works"()`.
  - BitwiseOperatorInConditional: a test of bits, `(flags & MASK) != 0` or `flags & 0x01`.
  - ConfusingMultipleReturns: a declaration with a type, `int i, n = 0`.
  - ChainedTest: a `test...()` whose result is used, as a test has none.
  - GetterMethodCouldBeProperty: a default method of an interface, which can't have properties.
  - UnnecessaryModOne: `x % 1` where `x` may be a decimal.
  - BrokenOddnessCheck: a `size()` or `length()`, never negative.
  - GrailsServletContextReference: `servletContext.contextPath`, `getResource(...)` and the like.
- ConsecutiveLiteralAppends no longer reports `append` on an object whose class, as far as the file shows, isn't a string builder or a writer.
- AssignCollectionSort and AssignCollectionUnique say that the call changes the list itself. They spoke of a second name for it, which `list.sort().first()` doesn't give.

## 0.38.0 (2026-12-31)

### Added

- JenkinsArguments, on by default: arguments that a Jenkins controller rejects, such as the rest of a string that a quote inside it ended (`sh "find -name "${n}""`), `${NAME}` without quotes, an argument given twice, and a missing or unknown argument of a `when` condition.

### Fixed

- A file with an operator in a command call inside an argument list, such as `foo(a b + c)` or GINQ's `over(orderby n in desc, m)`, is no longer skipped.
- AssignmentInConditional no longer reports the assignment of a match, `if (m = s =~ /re/)`, where the code goes on to read the groups.

## 0.37.0 (2026-12-31)

### Added

- AssertMessageAsCondition, on by default: `assert 'marge', person.name` checks nothing, as the part before the comma is the condition and a text is always true. It is what is left of an `assertEquals` turned into an `assert` by hand.
- The Jenkins rules report more of what a Jenkins controller rejects: sections, stages and `script` without a block, an empty `post` condition or `tools`, `timestamps` for `timestamps()`, a `when` with only `beforeAgent`, `docker` without an `image`, `agent` with two values, a second `pipeline { }` or one in `steps` or `node { }`, `log.info 'x'`, `return`, `throw` or `assert` in `steps`, and `credentials(ID)`.

### Fixed

- UnusedPrivateMethod and UnusedPrivateField no longer report a member of a Hubitat library, or of an app or driver with `#include`, that another file of the project uses.
- `--lint --fix` makes the IfStatementCouldBeTernary fix at the end of a run of `if`s that CouldBeSwitchStatement reports. It was tried and refused in every round, which took up to 19 seconds in a file of 1 MB.
- A `build` directory in a project that only Maven builds is searched, as Maven's output is in `target`. The project must have a `.gitignore` that names no `build`.
- For an unknown rule, `--explain` suggests a close match or points to `--rules` instead of printing every rule name. Thanks to @sahinlokman (#488).

## 0.36.3 (2026-12-31)

### Fixed

- Reports of rules that are off by default that were wrong, found by reading samples of every such rule's reports on public projects:
  - UnusedObject leaves `new Node(parent, 'name')` alone, as Groovy's `Node` adds itself to its parent
  - CoupledTestCase leaves JUnit's `DynamicTest` alone, which is no test class
  - GrailsMassAssignment leaves a copy of the map alone, `new LinkedHashMap(params)`
  - GrailsStatelessService leaves `lazyInit`, a setting of Grails, and `messageSource`, which Grails injects, alone. Both are in the default of its `ignoreFieldNames`.
- ModifiedWhileIterating no longer reports a change of a Jenkins folder's `properties` during the walk, which Jenkins allows.
- A file with `foo *args, 'x'`, `def static <T> T f(T t)` or `"${-> throw e}"` is read; it was skipped.

## 0.36.2 (2026-12-30)

### Changed

- EmptyCatchBlock leaves out a parameter named `_`, `expected` or anything that starts with `ignore`, such as the `ignored2` of a catch inside another. Its `ignoreRegex` sets the names, as before.

### Fixed

- Reports that were wrong, found by reading the default rules' reports on public projects:
  - nothing in the branches of an `if` or `?:` that asks for the Gradle version, `if (gradleMajor < 7) { jcenter() }`, is reported by GradleJcenter, GradleLeftShiftTask, GradleRemovedApi, GradleRemovedConfiguration or GradleSpaceAssignment
  - GradleRemovedApi takes `task exec(type: JavaExec) { }` for a task, not for the removed `exec { }`, and leaves the `destination` of Detekt's reports alone
- A local variable with a modifier, a type and no value, `private String a` in a method, is read, as Groovy 2.4 and 4 read it. The file was skipped with a `ParseError` (#480).

## 0.36.1 (2026-12-30)

### Fixed

- UnnecessarySemicolon keeps the `;` after `x as Map<A, List<B>>`. Groovy 2.4 and 2.5 don't compile the file without it, so `--fix` broke such a file for them. Groovy 3 and later never needed it.
- These are read now, as Groovy 2.4 and 4 read them. Each was skipped with a `ParseError` (#472):
  - a modifier beside `def` on a local variable: `def private a = 1`, `def static d`, `def final A.B a = g()`, `private def a = 1`
  - a comma after the last index: `new Server()[port: 1,]`
  - a named argument with its key in parentheses, in a call without parentheses: `href 'page', (TITLE): 'Back'`
  - a name after a quoted command name, before an `else`: `'error-code' key`
- A parameter with `private`, `protected`, `public` or `static`, `Server(private Log log)`, is read, as Groovy 4 reads it (#472).
- `def final String c = 'x'` is one declaration. It was read as a variable `String` and a value for `c`, so `UnusedVariable` could report `String` (#472).
- ModifiedWhileIterating no longer reports a script that changes Jenkins' extension lists during the walk, as the well-known one that turns off the CLI does. Jenkins allows it (#473). The same goes for `folder.healthMetrics`, `job.buildersList` and Jenkins' other lists of this kind.
- ModifiedWhileIterating no longer reports a change in an `if` when a `return` or `throw` after the `if` ends the walk.

## 0.36.0 (2026-12-30)

### Changed

- `--fix` fixes `UnusedVariable`, which is on by default, where nothing is lost: the declaration goes when its value is a constant, a closure, or a list or map of these, and `def x = foo()` becomes `foo()`. Any other value is only reported. In an editor this is a quick fix and no part of "Fix all", which can run on save, before a new variable is used. See [Fixing](docs/lint.md#fixing).
- `--fix` for `NoDef` and `VariableTypeRequired` gives a local variable the type of its value: `def x = 'a'` becomes `String x = 'a'`, when nothing of another class is assigned to it.
- `--fix` for `ExplicitCallToEqualsMethod` writes `'a'.equals(x)` as `x == 'a'` for a String `x`, and for `UnnecessarySelfAssignment` the argument `f(x = x)` as `f(x)`.

### Fixed

- A comment before what a rule looks at no longer hides it or stands for it (#416). `return /* c */ null`, `throw /* c */ new Error()`, `split(/* c */ '.')` and `extends /* c */ Specification` are read as without the comment. `String.format('%s %s', /* c */ a, b)`, `agent /* c */ any` in a pipeline and `equals` with a comment in it are no longer reported wrongly.
- `--fix` never drops a comment that is inside the code it replaces, as in `group: 'a', name: 'b', version: /* c */ '1'`. Such a place is only reported (#416).
- Linting deeply nested code takes a time that grows with its size alone for `<<`, `&&`, `||`, an empty `switch` and the variables of a script (#416). StringLeftShiftDiscarded looks for the declaration of the string through 200 nodes around the statement, about 100 nested blocks.
- UnusedPrivateField no longer reports a field whose type's name ends in `Extension` in a class with JUnit 5's `@ExtendWith`: the extension there can find it by reflection, as Dropwizard's does (#445).
- ChainedTest no longer reports the call of a method `test...()` that can't be a test: one that the file declares `private`, `static`, with parameters or with a result, and without `@Test` or the like (#444).
- UseCollectMany leaves alone a closure that ends in a call of `split`, `toArray`, `getBytes` or `listFiles`. They give an array, for which `collectMany` throws (#446).
- `--explain` knows CodeNarc's name `SpockMissingAssert`, and takes a rule's name with CodeNarc's category before it, as in `spock.SpockMissingAssert` (#447).
- A file with a lone `;` as the body of a `for`-in or `do` loop is read, `for (x in xs);` or `do ; while (c)`, and `--fix` keeps that `;`. So is one where a method with a bounded type parameter, `<T extends B> T f(T x) { }`, comes right after a field with a value. Both were skipped with a `ParseError` (#408).
- `--fix` for the ExplicitCallTo rules writes `a.plus(b).each { }` as `(a + b).each { }` again where that starts a statement; 0.35.1 only reported it (#459).
- `--fix` for ConfusingTernary no longer swaps the two values where one is an assignment without parentheses. `(a != b) ? c += 1 : c` became `(a == b) ? c : c += 1`, which doesn't compile. It is only reported now.
- ComparisonWithSelf takes no longer in deeply nested code than elsewhere (#460).

## 0.35.1 (2026-12-30)

### Fixed

- `--lint --fix` keeps the parentheses that a condition over several lines needs. `if (a` / `- b) { return 1 }` and `return 2` became `return a` / `- b ? 1 : 2`, which returns `a`; with `&&` at the start of the line the file no longer compiled on Groovy 2.4. This was so for UnnecessaryIfStatement, IfStatementCouldBeTernary, UnnecessaryTernaryExpression and the ExplicitCallTo rules, all off by default. The check that each fix goes through now drops one that leaves such a line.
- A file whose `#!` line ends in a space is formatted, and the space goes. It was skipped (#438).
- JUnitTestMethodWithoutAssert no longer says of a Spock feature that it asserts nothing where a `then:` or `expect:` block has a condition. It, JUnitPublicNonTestMethod and JUnitPublicProperty now also know a spec by its feature methods, so the base class can have any name.
- VoidMethodReturnsValue no longer reports a script that a Jenkins pipeline loads with `load`, known by the `return this` at its end. Jenkins rewrites its methods as it does a Jenkinsfile's, so there a `void` method may return a value. ClosureInGString looks at these scripts too.
- ModifiedWhileIterating no longer reports `i.each { i.remove() }`, where `i` is an Iterator: that is how to remove from the collection during the walk.
- Four reports no longer say what isn't always so. ModifiedWhileIterating adds that on a Map `m.each { m.remove(it) }` removes nothing, as `it` is an entry. ConfusingMultipleReturns doesn't call an `int` null. UnnecessaryModOne says that `x % 1` is zero for a whole number. UnnecessaryBooleanInstantiation names `Boolean.valueOf()` where the argument is no constant.
- `--syntax` and the language server no longer report the `$` of a regular expression in `"${f('^[0-9]{11}$')}"` in some triple-quoted strings, which Groovy reads.
- A few KB of repeated signs that make no sense, such as `}-` or `{!}` over and over, no longer keep groovyfmt busy for seconds. The parser's work after syntax errors is now limited too, by a count that is the same on every machine, and such a file is skipped with the message on too much work (#411).

## 0.35.0 (2026-12-29)

**A project with npm-groovy-lint's configuration can see more changes from `groovyfmt` and more reports from `groovyfmt --check` and `--lint`:**

- Where the main rules on spaces are on, formatting now fixes the spaces within lines, as `normalize_spacing = true` does. To keep them, convert the file with `--import-codenarc` and leave that setting out.
- `.nf` files are formatted, except for their `script:`, `shell:` and `stub:` sections.
- A `.groovylintrc.yml` or `.groovylintrc.yaml` now decides the rules. Until now such a project got groovyfmt's defaults, with a warning.

### Added

- `map_entry_colon` sets the spaces around the `:` of map entries and named arguments, with `normalize_spacing`: `"after"` (`key: value`, the default), `"before"`, `"both"` or `"none"`.
- `.groovylintrc.yml` and `.groovylintrc.yaml` are read as `.groovylintrc.json` is, by `--config` and `--import-codenarc` too. A new dependency, saphyr-parser, reads the YAML. A `.groovylintrc.js` or `.cjs` still isn't read, as it is code, nor is a `.groovylintrc` without an ending, at which npm-groovy-lint 19 stops with an error.
- Nextflow's types are read in `.nf` files: `index: Path?`, `names: List<String> = []`, `samples: Channel<Sample> { .. }`, typed parameters and `-> Boolean` after them. Such a file was skipped with a `ParseError`. No other file is read differently. See [Nextflow](docs/usage.md#nextflow).
- Four more CodeNarc rules, all off by default: `ClosureInGString`, `NoScriptBindings`, `SpaceAfterCommentDelimiter` and `SpaceBeforeCommentDelimiter`. `--fix` adds the space for the two on comments. Of CodeNarc 3.7.0's rules only the five that need compiled classes and `CrapMetric` are left.
- CodeNarc's `SpockMissingAssert` is known by that name. `--import-codenarc` and an npm-groovy-lint configuration that turn it on set `SpockUnassertedCondition`, groovyfmt's rule for the same mistake, with the severity they give it. Suppression comments and `@SuppressWarnings` take either name.

### Changed

- A `.groovylintrc.json` in use turns on `normalize_spacing` where SpaceAfterComma, SpaceAroundOperator, SpaceAfterOpeningBrace, SpaceBeforeClosingBrace and SpaceBeforeOpeningBrace are on. `--import-codenarc` writes the setting instead of a comment. With fewer of them it stays a comment.
- The options of SpaceAroundMapEntryColon become `map_entry_colon`. Turned on without options, the rule asks for `key:value`, and formatting now does that.
- `normalize_spacing` puts the missing space after an operator that has one only before it, `x = a -b` or `s +'"'`. Groovy 2.4 to 5 read both the same. A statement that starts so (`println -1`) stays as written.
- `--fix` for ExplicitArrayListInstantiation and ExplicitLinkedHashMapInstantiation also replaces the last value of a `?:` (`c ? x : new LinkedHashMap()`). A comment that names `@CompileStatic` or `@TypeChecked` no longer holds these and other fixes back.
- A directory named `build` beside a build file is searched when it holds a Groovy file itself and its git repository has a `.gitignore`, none of which names a `build`. A build's output is still skipped.
- `.nf` files are formatted where npm-groovy-lint's configuration is in use, as that tool does, and where one is named on the command line. `script:`, `shell:` and `stub:` sections stay as they are, and so does the deeper indentation below a label. See [Nextflow](docs/usage.md#nextflow).
- `UnnecessaryDefInVariableDeclaration` fixes `def String x, y` too.
- `--import-codenarc` lists `CrapMetric` on its own, as a rule that needs a report on test coverage.

### Fixed

- `double e, g` and `Foo a, b = 1` are read as declarations, as Groovy 2.4 to 5 do when the type is a primitive or starts with a capital letter. They were read as calls, so `UnusedVariable`, `NoDouble` and others missed their names (#426). `foo a, b` is still a call.
- Lint rules see every name of `double h = 1, i = 2`, `final int m = 1, n = 2` and `int[] a, b`, each with its own value. `UnusedVariable` and others looked at the first name only (#426).
- `ModifiedWhileIterating` and `JenkinsEnvBooleanComparison` take `List xs = []` and `Map env = [:]` for a variable of its own, as they did `def xs = []`.
- `UnusedVariable` leaves `def KEY = 'a'` and `String KEY = 'a'` in a declarative pipeline's `environment { }` alone. Jenkins reads them as `KEY = 'a'`, so they are environment variables and not local ones.

## 0.34.0 (2026-12-29)

**A `.groovylintrc.json` now decides the rules and the indentation of a project without a `.groovyfmt.toml`.** Such a project used groovyfmt's defaults until now, so its lint results can change, and its formatting if that file sets an indentation other than 4. An empty `.groovyfmt.toml` in the project's root keeps the defaults.

### Added

- npm-groovy-lint's configuration is read where there is no `.groovyfmt.toml`: `.groovylintrc.json`, or `groovylintConfig` in `package.json`, with its presets, rules, severities, options and rulesets, and the indentation. `--config` takes one too. One line on stderr says how much of it isn't used. The JavaScript and YAML forms aren't read; a warning says so, and `--strict` makes it an error. See [configuration](docs/configuration.md#npm-groovy-lints-configuration).
- `--lint` takes `*.nf` files where npm-groovy-lint's configuration is in use, as that tool does. They are never formatted, and Nextflow's typed syntax isn't read yet.
- `--import-codenarc` lists SpaceAfterNotOperator, SpaceAfterSemicolon and SpaceAroundMapEntryColon as rules the formatter covers with `normalize_spacing`.
- 223 more CodeNarc rules, all off by default, with CodeNarc's names and options. `--fix` fixes the ones where the code does the same afterwards on Groovy 2.4 to 5. [The list](docs/lint.md#rules) says which. A project's `.groovylintrc.json` turns on what it names; in `.groovyfmt.toml` a line does, `NoDef = true`. By section of that list:
  - Names: `AbstractClassName`, `ClassName`, `FieldName`, `InterfaceName`, `MethodName`, `PackageName`, `PackageNameMatchesFilePath`, `ParameterName`, `PropertyName`, `VariableName`.
  - Sizes and complexity: `AbcMetric`, `ClassSize`, `CyclomaticComplexity`, `LineLength`, `MethodCount`, `MethodSize`, `NestedBlockDepth`, `ParameterCount`.
  - What a project rules out: `IllegalClassMember`, `IllegalClassReference`, `IllegalPackageReference`, `IllegalRegex`, `IllegalString`, `IllegalSubclass`, `RequiredRegex`, `RequiredString`.
  - Unnecessary code: `UnnecessaryCatchBlock`, `UnnecessaryConstructor`, `UnnecessaryDefInFieldDeclaration`, `UnnecessaryDefInMethodDeclaration`, `UnnecessaryDefInVariableDeclaration`, `UnnecessaryElseStatement`, `UnnecessaryFinalOnPrivateMethod`, `UnnecessaryIfStatement`, `UnnecessaryNullCheck`, `UnnecessaryNullCheckBeforeInstanceOf`, `UnnecessaryOverridingMethod`, `UnnecessaryPublicModifier`, `UnnecessaryReturnKeyword`, `UnnecessaryTernaryExpression`, `UnnecessaryTransientModifier`.
  - Unnecessary calls and literals: `UnnecessaryBigDecimalInstantiation`, `UnnecessaryBigIntegerInstantiation`, `UnnecessaryBooleanInstantiation`, `UnnecessaryCallForLastElement`, `UnnecessaryCallToSubstring`, `UnnecessaryCast`, `UnnecessaryCollectCall`, `UnnecessaryDotClass`, `UnnecessaryDoubleInstantiation`, `UnnecessaryFail`, `UnnecessaryFloatInstantiation`, `UnnecessaryGetter`, `UnnecessaryInstantiationToGetClass`, `UnnecessaryIntegerInstantiation`, `UnnecessaryLongInstantiation`, `UnnecessaryObjectReferences`, `UnnecessaryPackageReference`, `UnnecessaryParenthesesForMethodCallWithClosure`, `UnnecessarySafeNavigationOperator`, `UnnecessarySetter`, `UnnecessaryStringInstantiation`, `UnnecessaryToString`.
  - Simplifications: `AddEmptyString`, `ConfusingTernary`, `ConsecutiveLiteralAppends`, `ConsecutiveStringConcatenation`, `CouldBeElvis`, `IfStatementCouldBeTernary`, `InvertedCondition`, `InvertedIfElse`, `TernaryCouldBeElvis`.
  - Groovy's own syntax: `ExplicitArrayListInstantiation`, `ExplicitCallToAndMethod`, `ExplicitCallToCompareToMethod`, `ExplicitCallToDivMethod`, `ExplicitCallToEqualsMethod`, `ExplicitCallToGetAtMethod`, `ExplicitCallToLeftShiftMethod`, `ExplicitCallToMinusMethod`, `ExplicitCallToModMethod`, `ExplicitCallToMultiplyMethod`, `ExplicitCallToOrMethod`, `ExplicitCallToPlusMethod`, `ExplicitCallToPowerMethod`, `ExplicitCallToPutAtMethod`, `ExplicitCallToRightShiftMethod`, `ExplicitCallToXorMethod`, `ExplicitHashMapInstantiation`, `ExplicitHashSetInstantiation`, `ExplicitLinkedHashMapInstantiation`, `ExplicitLinkedListInstantiation`, `ExplicitStackInstantiation`, `ExplicitTreeSetInstantiation`.
  - Things to avoid: `CloseWithoutCloseable`, `Instanceof`, `JUnitPublicNonTestMethod`, `JUnitTestMethodWithoutAssert`, `Println`, `StatelessClass`, `SystemErrPrint`, `SystemOutPrint`.
  - Style: `CouldBeSwitchStatement`, `FactoryMethodName`, `GetterMethodCouldBeProperty`, `ImplementationAsType`, `ImplicitClosureParameter`, `JUnitPublicProperty`, `JavaIoPackageAccess`, `NestedForLoop`, `NoDouble`, `ParameterReassignment`, `PrivateFieldCouldBeFinal`, `StaticFieldsBeforeInstanceFields`, `StaticMethodsBeforeInstanceMethods`.
  - Classes and members: `AbstractClassWithPublicConstructor`, `AbstractClassWithoutAbstractMethod`, `AssignCollectionSort`, `AssignCollectionUnique`, `CloneWithoutCloneable`, `ConstantsOnlyInterface`, `DirectConnectionManagement`, `EmptyMethodInAbstractClass`, `FinalClassWithProtectedMember`, `JdbcConnectionReference`, `JdbcResultSetReference`, `JdbcStatementReference`, `MissingOverrideAnnotation`, `NoFloat`, `NoJavaUtilDate`, `NonFinalSubclassOfSensitiveInterface`, `OptionalCollectionReturnType`, `OptionalField`, `OptionalMethodParameter`, `PublicInstanceField`, `PublicMethodsBeforeNonPublicMethods`, `StatelessSingleton`, `SwallowThreadDeath`, `SystemRunFinalizersOnExit`, `UnsafeImplementationAsMap`, `UseCollectMany`, `UseCollectNested`, `VolatileLongOrDoubleField`.
  - Javadoc: `JavadocConsecutiveEmptyLines`, `JavadocEmptyAuthorTag`, `JavadocEmptyExceptionTag`, `JavadocEmptyFirstLine`, `JavadocEmptyLastLine`, `JavadocEmptyParamTag`, `JavadocEmptyReturnTag`, `JavadocEmptySeeTag`, `JavadocEmptySinceTag`, `JavadocEmptyThrowsTag`, `JavadocEmptyVersionTag`, `JavadocMissingExceptionDescription`, `JavadocMissingParamDescription`, `JavadocMissingThrowsDescription`.
  - Grails: `GrailsDomainGormMethods`, `GrailsDomainHasEquals`, `GrailsDomainHasToString`, `GrailsDomainReservedSqlKeywordName`, `GrailsDomainStringPropertyMaxSize`, `GrailsDomainWithServiceReference`, `GrailsDuplicateConstraint`, `GrailsDuplicateMapping`, `GrailsPublicControllerMethod`, `GrailsServletContextReference`, `GrailsStatelessService`.
  - JUnit tests: `ChainedTest`, `CoupledTestCase`, `JUnitAssertAlwaysFails`, `JUnitAssertAlwaysSucceeds`, `JUnitAssertEqualsConstantActualValue`, `JUnitFailWithoutMessage`, `JUnitPublicField`, `JUnitSetUpCallsSuper`, `JUnitStyleAssertions`, `JUnitTearDownCallsSuper`, `JUnitUnnecessarySetUp`, `JUnitUnnecessaryTearDown`, `JUnitUnnecessaryThrowsException`, `SpockIgnoreRestUsed`, `UseAssertEqualsInsteadOfAssertTrue`, `UseAssertFalseInsteadOfNegation`, `UseAssertNullInsteadOfAssertEquals`, `UseAssertSameInsteadOfAssertTrue`, `UseAssertTrueInsteadOfAssertEquals`, `UseAssertTrueInsteadOfNegation`.
  - Layout: `BlankLineBeforePackage`, `BlockEndsWithBlankLine`, `BlockStartsWithBlankLine`, `ClassEndsWithBlankLine`, `ClassStartsWithBlankLine`, `ClosureStatementOnOpeningLineOfMultipleLineClosure`, `MissingBlankLineAfterImports`, `MissingBlankLineAfterPackage`, `MissingBlankLineBeforeAnnotatedField`, `NoTabCharacter`, `TrailingComma`.
  - Braces: `BracesForClass`, `BracesForForLoop`, `BracesForIfElse`, `BracesForMethod`, `BracesForTryCatchFinally`, `ElseBlockBraces`, `ForStatementBraces`, `IfStatementBraces`, `WhileStatementBraces`.
  - Types and conventions: `ClassJavadoc`, `ClosureAsLastMethodParameter`, `CompileStatic`, `FieldTypeRequired`, `ImplicitReturnStatement`, `MethodParameterTypeRequired`, `MethodReturnTypeRequired`, `MisorderedStaticImports`, `NoDef`, `NoWildcardImports`, `VariableTypeRequired`.
  - Duplicates: `DuplicateListLiteral`, `DuplicateMapLiteral`, `DuplicateNumberLiteral`, `DuplicateStringLiteral`.
- The 16 on sizes and complexity and on what a project rules out can have several settings: `IllegalRegex = [{ regex = 'a' }, { regex = 'b' }]`. `--import-codenarc` carries over each one a CodeNarc configuration has.
- A lint rule can have options, with CodeNarc's names: `UnusedVariable = { ignoreVariableNames = "tmp*", severity = "error" }`. Every rule takes `applyToFileNames`, `applyToFilesMatching`, `applyToClassNames`, the three `doNotApplyTo...` ones and `violationMessage`; EmptyCatchBlock, UnusedPrivateField, UnusedVariable, UnusedMethodParameter, UnusedPrivateMethodParameter and BuilderMethodWithSideEffects have some of their own. `--explain` and `--rules` show them, and `--import-codenarc` carries the properties over from every format it reads. Regular expressions are Java's, less what can't be matched in linear time; a config with one that isn't supported is an error that says why.
- npm-groovy-lint's comments suppress reports, and hold back `--fix`: `groovylint-disable`, `groovylint-enable`, `groovylint-disable-line` and `groovylint-disable-next-line`, with rule names or without.
- An option that a `.groovylintrc.json` gives as a JSON list is read: `"ignoreNumbers": [0, 1]` counts as `"0, 1"`. It was left out, with a note.
- VoidMethodReturnsValue (on by default) reports a `return` with a value in a `void` method, a constructor or a static initializer, which Groovy doesn't compile.
- UnescapedDollar (on by default) reports a `$` in a double-quoted string with neither a name nor `{` after it, as in `"echo $(date)"`, which Groovy doesn't compile.

### Changed

- `normalize_spacing` removes the space before the `(` of a call whatever is done with its result: `sh (x).trim()`, `foo (x) + 1`. It left these as written, but Groovy 2.4 to 5 read them the same without the space. It also removes the whitespace at the end of the lines of a comment.
- UnusedImport reports an import whose class the file only names in full: `a.b.C.f()` needs no `import a.b.C`.
- `--import-codenarc` sets `indent` from the indentation of the source. It was a comment.
- `normalize_spacing` removes the space after `!` before anything: `! -x` and `! [].any()` were left as written.
- The messages of lint rules cut a name or an expression of over 100 characters to 97 and `...`. UnnecessaryGString still shows its string in full.
- ComparisonWithSelf reports `x.equals(x)` and `x.compareTo(x)`.
- DuplicateImport reports an import that an annotated one already has: `import a.*` after `@Grab(...) import a.*`.
- UnusedVariable reports a variable whose name is only in its own value: `def x = env.x`. Until now that counted as a use.
- UnusedVariable doesn't take the name of a property, a method of something else or a key for the variable: `a.x`, `a.x()`, `[x: 1]`, `f(x: 1)`.
- A rule that a `.groovylintrc.json` turns on without a severity has the severity npm-groovy-lint shows for it, so `UnusedImport` is an info there. It was a warning. The exit status changes only with a `--fail-on` or `fail_on` above `info`.
- `groovyfmt-ignore-end A` ends only the rule A. After `groovyfmt-ignore-start A, B` it ended both. A bare `groovyfmt-ignore-end` still ends all.

### Fixed

- Whitespace after the end of a string or comment over several lines is removed, as at the end of any other line. It was kept.
- UnnecessarySemicolon, on by default, leaves the `;` that is all the last label of a `switch` has: `default: ;`, also with a comment or on its own line. `--fix` removed it, and Groovy 3, 4 and 5 don't compile a label right before the `}`; 2.4 does. 0.33.0 does this too.
- A file with thousands of comments or annotations that suppress reports is linted in time that grows with its size. With 40,000 regions left open in a file it took 7.4 s, and now takes 0.3 s.
  A rule named twice in one such comment is no longer said to match nothing the second time (UnusedSuppression).
- CodeNarc's suppressions cover what they do there in more cases. `codenarc-enable A` after `codenarc-disable A, B` leaves B off, and A is on again from that line. The directives count anywhere in a comment (`// NOPMD codenarc-disable-line A`). `@SuppressWarnings` on the only class of a file, or on its package, covers the whole file, and on an enum constant that constant.
- `groovyfmt-ignore` covers its own line when the code comes after it, `/* groovyfmt-ignore UnusedImport */ import a.B`, and a comment of several lines covers the line after its end. It covered the line after its first. `groovyfmt-ignore: UnusedImport`, with a colon, counts too. Alone on the first line of a file with a byte order mark it covers the next line; it covered its own.
- JenkinsEnvironmentEntry, on by default, no longer reports a value with a comment before it in parentheses, `A = (/* c */ 'a')`. Other rules read such a value too.
- Default rules no longer report these:
  - UnusedVariable, UnusedPrivateField and UnusedPrivateMethod: a name with a letter outside of ASCII that is only used in a string, `"$grün"`. The same for UnusedMethodParameter.
  - UnusedVariable: the types of a template's model, `modelTypes = { String title }`, and of any closure passed to a call that holds nothing but declarations without a value.
  - UnusedVariable: a variable that is only used in a `case` with several values, `case 1, name:`.
  - ReturnFromFinallyBlock, ThrowExceptionFromFinallyBlock and AssertWithinFinallyBlock reported a statement in nested `finally` blocks once for each of them. It is one report now.
- Code nested over 2,000 levels deep in a Spock `expect:` or `then:` block no longer overflows the stack, which ended the whole run. Five other checks that followed nested code in the same way have been changed too.
- Lint takes time in proportion to a file's length for four things where 4 times the code took up to 16 times as long: a class with many private methods named as operators (4,000 `private A minus(...)` took 20 s), deeply nested classes with private members, nested `finally` blocks, and nested closures in a Spock `expect:` or `then:` block.
- Lint takes time in proportion to a file's length for a class or a method with as many annotations as it has members or statements. With 8,000 of each, the default rules took 8 s on private fields (UnusedPrivateField) and now take 0.1 s. The same goes for EmptyMethod, BuilderMethodWithSideEffects, CompareToWithoutComparable, EqualsOverloaded, SerialVersionUID, SynchronizedReadObjectMethod, WaitOutsideOfWhileLoop, AssignmentToStaticFieldFromInstanceMethod and UnusedSuppression. A closure with thousands of parameters and `a << b` statements (StringLeftShiftDiscarded, 5 s) and a class with thousands of interfaces and `serialPersistentFields` (SerialPersistentFields, 7 s) take 0.1 s too. So does one declaration of thousands of names (SerialVersionUID, LoggingSwallowsStacktrace).
- A line that starts with `+` or `-` now stands on its own, as in Groovy, so formatting moves it left: a row `-5 || 0` of a Spock table lines up with the others, and so does `++x`. A `+ 'b'` that moves left often shows a `+` lost from the end of the line before ([#399](https://github.com/costajohnt/groovyfmt/issues/399)).
- A command call whose argument starts with a name reads as one statement: `println x`, `delete fileTree(dir) { ... }`, `foo a + b`. It read as two, or with a closure as a method `fileTree` whose type is `delete`. `String x` with no value is a declaration, `f { }.g()` calls `g` on what `f` returns, and a `/* */` at the start of a line no longer joins its statement to the one before. In 24,072 files of seven open source projects, 1,898 read differently.
  - Lint rules see these as they are. UnusedVariable also reports an unused `String x`. UnusedMethodParameter no longer takes a call for a method, and GradleRemovedApi no longer reports a bare read of a report's `destination`.
  - With `max_line_length`, a long line that starts with such a call or with `f { }` can break: `resultOf { a } == 'x'` after the `==`. No file's formatting changes without that option.
- `--fix` removes several semicolons in a row (`a();;;`) in one pass. It took a pass for each, and left a file with more than 64 in a row as it was.
- `--fix` makes at most 16 passes over a file, one for each level of fixes nested in one another, and keeps what they fixed in a file that needs more. It made 64, and threw them away. No file of the 24,000 in the test corpus needs more than 4.
- `--fix` no longer drops a fix because another report in the file gets one by it.
- The regular expressions of all configs in a run may take 8 MB of memory together, and equal ones are compiled once. Each had a limit of its own, so a config with many could take gigabytes. One that goes over is an error, which names it. A run that only formats compiles none, and the language server reads a config again only when it or a ruleset of it has changed.
- `--import-codenarc` stops with an error where the references in a ruleset take more than 16 MiB with the rules they copy, or are more than 10,000. It could use up the memory below its limit of 100,000.
- The regular expressions of options match as in Java in more places:
  - With `(?x)`, a `[` in a comment is part of the comment, and white space in `\Q...\E` counts.
  - `.` doesn't match U+0085, U+2028 and U+2029.
  - `(?m)(?-m)a$` matches at the end of a file and not at the end of each line.
  - `(?m)^$` doesn't report the end of a file that ends in a line break.
  - `[+--]` and `[--|]` are ranges. The first was an error, the second only a `-`.
  - What Java refuses is refused (`a{,2}`, `\u{41}`), and so is what differs: a `{` after `\R`, a `-` after `\v` in a class, an empty `\Q\E`.
- A baseline that is a FIFO is an error. groovyfmt waited for it to be written to.
- A file that ends in the middle of a deeply nested expression, such as `x = ` and thousands of `!`, ended `--syntax`, `--strict`, `-v` and the language server with a stack overflow. It is now reported like any other file that doesn't parse.
- `--fix` is faster on a file with thousands of fixes.
- `--lint --fix` left a file alone when the fixes of two rules passed its checks alone but not together. It now makes those that go together, and the others after them.
- `--import-codenarc` works out the escapes in the strings of a Groovy ruleset and in `codenarc.properties` (`'\\w'` is `\w`).
- `DeadCode` took time that grew with the square of the nesting: each jump in nested blocks now costs the same however deep it is.
- Linting a long `else if` chain, or comparisons in deeply nested blocks, takes linear time.
- A long line with many `#` or `\/`, or with many closures, calls or indexes that open and don't close, is read in time that grows with its length. 64 KB of `a#` on one line took 16 s, and 1 MB of `a{` 7 s; they now take 0.2 s and 0.8 s.

## 0.33.0 (2026-12-28)

`--lint` has 188 rules, 96 of them new, and 17 of the new ones are on by default. A run that passed with 0.32.1 can fail with this version if one of them reports something. In 23,981 files of seven open source projects they make 15 reports, in 9 files. Turn a rule off with `RuleName = false` in `[lint]`, or accept what is there with `--write-baseline`. The 17 are DoubleCheckedLocking, EnumCustomSerializationIgnored, GroovyLangImmutable, InconsistentPropertyLocking, InconsistentPropertySynchronization, JUnitLostTest, ParameterAssignmentInFilterClosure, SerialPersistentFields, SerialVersionUID, StaticDateFormatField, StaticSimpleDateFormatField, SynchronizedOnBoxedPrimitive, SynchronizedOnReentrantLock, SynchronizedOnString, UnnecessaryCollectionCall, UnusedArray and WaitOutsideOfWhileLoop.

### Added

- 41 lint rules on exceptions and on code that several threads run, named as in CodeNarc so that its configurations carry over: 17 on exceptions (`CatchException`, `ThrowRuntimeException`, `ReturnNullFromCatchBlock` and others) and 24 on concurrency (`StaticDateFormatField`, `DoubleCheckedLocking`, `SynchronizedOnString` and others). 9 of the concurrency rules are on by default, the rest off. `--import-codenarc` carries them all over.
- 17 more CodeNarc rules, on security (`GrailsMassAssignment`, `InsecureRandom`, `NonFinalPublicField` and others), serialization (`SerialVersionUID` and others) and logging (`PrintStackTrace`, `LoggerForDifferentClass` and others). Three of the serialization rules are on by default.
- 37 more CodeNarc rules, on declarations (`CompareToWithoutComparable`, `ReturnsNullInsteadOfEmptyCollection`, `UnusedPrivateMethodParameter` and others) and on calls and literals (`ParameterAssignmentInFilterClosure`, `UnnecessarySelfAssignment`, `GStringAsMapKey` and others). Four are on by default. `--fix` writes `10L` for a `10l` that LongLiteralWithLowerCaseL reports.
- JUnitLostTest, on by default: a `void testX()` without `@Test` in a JUnit 4 or 5 class, which JUnit never runs.
- A lint rule can have a severity: `DeadCode = "error"`, `"warning"` (what `true` means) or `"info"` in `[lint]`. It shows in every output format and in editors. `--fail-on error|warning|info|none`, or `fail_on` in `[lint]`, sets which severities make `--lint` exit 1; by default any violation does, as before. `--import-codenarc` carries over npm-groovy-lint severities and CodeNarc priorities.
- Lint presets: `extends = ["recommended", "gradle"]` in `[lint]`, with `recommended` (the defaults), `all`, `gradle`, `jenkins` and `spock`. A rule's own setting wins. `--rules` says in brackets what in the config decides a rule's state.
- `--lint --fix=UnusedImport,DuplicateImport` fixes only those rules, and `--fix=-UnusedImport` all but that one.
- `--lint --stdin` reports the violations in stdin, in every output format, as the file `--stdin-filepath` names.
- `--output-format checkstyle` (Jenkins and other CI tools), `gitlab` (Code Quality) and `html` for `--lint` and `--syntax`.
- With `--output-format sarif`, `checkstyle` or `gitlab`, stderr says how many files were skipped, which these formats have no place for.
- SARIF: each rule has a `fullDescription` and a `helpUri`, and each lint result a partial fingerprint that doesn't change when its line moves.
- `groovyfmt --lsp` goes to the definition of a Jenkins shared library step: from `deployApp(...)` to the `call` methods of `vars/deployApp.groovy`, and from `rollback` in `deployApp.rollback()` to that method. Find references lists the uses of a step, or of one of its methods, in the project. Hover shows a step's signatures and its help, `vars/deployApp.txt`. ([#346](https://github.com/costajohnt/groovyfmt/issues/346))

### Fixed

- GradleRemovedApi no longer reports a property read in the `rename { }` of a `from('LICENSE') { }` when no such file is beside the build script. Gradle never runs that closure, and the Fabric mod template puts it in many mods whose file is `LICENSE.txt`.
- Four gaps in how groovyfmt treats a repository it doesn't trust. ([#310](https://github.com/costajohnt/groovyfmt/issues/310))
  - The warning about an unknown lint rule escapes the rule's name, as every other message does.
  - Bidirectional text controls and U+2028/2029 in file names and messages are escaped, and `--diff` withholds a patch whose code holds one that reorders text.
  - A SARIF message can't hold a link from quoted source.
  - `--changed-since` doesn't run the repository's `core.fsmonitor` command or git hooks.
- `--lint --fix` no longer makes five changes that broke or altered code. ([#308](https://github.com/costajohnt/groovyfmt/issues/308))
  - UnnecessarySemicolon keeps the `;` in `static FOO;` before a constructor or an unmodified method, and in `def FOO;` before a call. Without it, Groovy 3 and 4 read one method returning type `FOO`.
  - GradleSpaceAssignment leaves `version '1.0'` alone when the script declares its own `version` method with a parameter.
  - GradleRemovedApi puts its import below a `package` line, not above it, and uses the file's line endings.
  - GradleDependencyParentheses leaves `Impl(foo)` and `Impl(foo())` alone: without the parentheses they declare a variable and a method.
- DuplicateCondition no longer reports a branch when a condition between the two may have changed the answer, as in `if (x) … else if ((x = y()) && q) … else if (x)`. ([#309](https://github.com/costajohnt/groovyfmt/issues/309))
- EqualsOverloaded no longer says `==` ignores a typed `equals`. Groovy calls it when the argument has that type; `contains` and map or set lookups don't. ([#309](https://github.com/costajohnt/groovyfmt/issues/309))
- Small repetitive files no longer take seconds: a `.gradle` file of deeply nested calls or blocks, a method chain over thousands of lines, and thousands of lone `;` or copies of one import. A 3 KB nested `.gradle` file took 12 s to lint. ([#311](https://github.com/costajohnt/groovyfmt/issues/311))
- A long line of command calls with operators after a braceless `if` (`if (x) o.f a - …`) parses in linear time. ([#312](https://github.com/costajohnt/groovyfmt/issues/312))
- A small crafted file can no longer hold groovyfmt up for minutes. ([#312](https://github.com/costajohnt/groovyfmt/issues/312))
  - A file of thousands of chained casts or lambdas is reported as one that doesn't parse once it takes far more work than its size explains. Of 55,000 real files none comes near the limit.
  - `--syntax` takes linear time on deeply nested ternaries, maps, `else if` chains, `return`s and generics, and on thousands of invalid `$` or `\` escapes. Formatting does on nested generics, and `--lint` on thousands of violations on one line.
  - `--lint` skips a file nested over 5,000 levels deep; the deepest real one has 236.
  - A `build.gradle` or Jenkinsfile with thousands of words on one line lints in linear time; 4 KB of `a a a ...` took 12 s. So do thousands of discarded `s << x` or `env.X == true` lines, and a check inside deeply nested blocks no longer costs more than the nesting: 500 `a { b == b` (6 KB) took 2 s, and 2,000 `a.size() < 0 &&` in a row over 20 s.
  - `--write-baseline`, and linting with a baseline, take linear time on many violations on one line.
- `normalize_spacing` and `max_line_length` apply on the first run to a file where a trailing space changed how a call reads (`foo x ` with `? 1 : 2` on the next line). The first run left the file's spacing alone and a second changed it, so `--check` failed after formatting. ([#312](https://github.com/costajohnt/groovyfmt/issues/312))
- A field named `sealed` followed by a member with a modifier (`boolean sealed` then `private A() { }`) now parses. ([#312](https://github.com/costajohnt/groovyfmt/issues/312))
- Three shapes now parse:
  - A command call whose argument goes on on the next line, with a trailing space or a comment after the first part: `x.url isSnapshot // why` then `? 'a' : 'b'`. ([#312](https://github.com/costajohnt/groovyfmt/issues/312))
  - `if (a) x.y else` with the `else` body on the next line. ([#312](https://github.com/costajohnt/groovyfmt/issues/312))
  - Two comparisons that look like type arguments, before a call with a literal argument: `a<b>f(1, c)`. ([#304](https://github.com/costajohnt/groovyfmt/issues/304))
- One statement is no longer read as two, in about 400 of 55,000 real files. Where both readings were possible the choice was arbitrary, and a comment on the line before could change it: `minifyEnabled false // no` then `proguardFiles getDefaultProguardFile('x'), 'y'`, or `void f() { }` or `List<String> f(x) { }` in a script. The body of such a method with its `{` on the next line was indented one step too far, its parameters weren't wrapped, and rules about methods skipped it. With `max_line_length`, a few long lines that were left alone are now wrapped, after `||`, `?` or `:`: 3 in the 24,065 files we compared.
- A line that starts with `[` after `if (x) return` isn't read as the value returned. The block it opens was indented one step too far.
- `normalize_spacing` keeps the space in `(width) - 1`. The grammar reads a cast of `-1`, so it became `(width) -1`. ([#321](https://github.com/costajohnt/groovyfmt/issues/321))

### Changed

- The Linux binaries (the release archives, npm and Docker) lint and check about 4 times faster on x86_64 and 8 times on arm64. On the spock repository, medians of 11 runs on two 6-core machines: `--lint` went from 1663 to 460 ms on a busy x86_64 one and from 569 to 69 ms on an idle arm64 one, and `--check` from 1477 to 357 ms and from 447 to 49 ms. They are static musl builds, and musl's `malloc` takes one lock for the whole process, so with several threads they mostly waited for it. They now use mimalloc, and use more memory: 92 MB at the peak to lint spock, where it was 19 MB, and 179 MB to lint gradle, where it was 76 MB.
- The Gradle plugin checks the binary it downloads for its own version against a checksum it carries, not the one beside the release. ([#313](https://github.com/costajohnt/groovyfmt/issues/313))
- `--lint` is faster in large projects. The project-wide scans behind the Spock and unused private member rules use every core, and the Spock scan doesn't run when every Spock rule and UnusedSuppression are off. `--lint --fix` no longer lints a file a second time when it has nothing to fix. ([#316](https://github.com/costajohnt/groovyfmt/issues/316))
- `--lint` takes about a third less time on large projects. To know whether a base class is a Spock spec it parsed every file of the project; now it parses only the files that may declare that class. The search for uses of private members builds its index on every core.
- The language server skips the diagnostics of a change when a newer one of the same document is already waiting, so it keeps up with typing in a large file. After a save it parses only the files that changed for the Spock rules, not the whole project. A client that supports `codeAction/resolve` gets a fix's edit when the user picks it, so moving the cursor no longer works out every fix. ([#317](https://github.com/costajohnt/groovyfmt/issues/317))
- Linting and formatting do less work per node of the syntax tree: `--lint` takes about 10% less time and `--check` about 8% less.

## 0.32.1 (2026-12-23)

### Fixed

- Five valid Groovy 3 and 4 forms now parse: `var` before a type (`var Map<K, V> m = x`), `in` with a generic type before `&&` or `||`, type arguments with a line break before the closing `>`, a method named `as` called first in a closure (`{ as(it, 1) }`), and a slashy string over several lines with a method called on it (`/.stripMargin()`). ([#304](https://github.com/costajohnt/groovyfmt/issues/304))
- JetBrains plugin: built and tested against LSP4IJ 0.30.1. LSP4IJ 0.30.1 and later no longer leave a `groovyfmt --lsp` process running when a settings change restarts the server during startup; update LSP4IJ in the IDE to get the fix. ([#97](https://github.com/costajohnt/groovyfmt/issues/97))

## 0.32.0 (2026-11-20)

### Added

Three more rules, on by default, mined the same way as 0.31.0's. On the corpus they reported 66 places, about 58 of them real bugs. ([#294](https://github.com/costajohnt/groovyfmt/issues/294))

- DuplicateCondition reports an `else if` whose condition is the same code as an earlier one in the chain, so its branch never runs.
- ModifiedWhileIterating reports `for (x in xs)` or `xs.each { }` whose body adds to, removes from or clears `xs`, which throws ConcurrentModificationException on the next step. Not when `break`, `return` or `throw` follows the change, or the file declares `xs` as a concurrent or copy-on-write collection.
- StringFormatArguments reports `String.format` with a literal pattern whose conversions and arguments don't match in number: too few throw MissingFormatArgumentException, too many are never printed.

## 0.31.0 (2026-11-20)

### Added

Five rules, all on by default, from bug patterns behind the upstream fixes. On the corpus they reported 31 places, 30 of them real bugs. ([#291](https://github.com/costajohnt/groovyfmt/issues/291))

- UnintendedRegexPattern reports a quoted `.` or `|` given to `split`, `replaceAll` or `replaceFirst`, which read a regular expression: `version.split('.')` is an empty array and `name.replaceAll('.', '-')` is all dashes. `replaceAll('.', ' ')` with one character other than a separator (`_ - / : , ; |`), which builds a run as long as the text on purpose, is left alone, and so is a `split` on `Pattern.compile(...)` or Guava's `Splitter.on(...)`.
- ContradictoryComparison reports `x != 'a' || x != 'b'` (always true) and `x == 1 && x == 2` (never true) anywhere in one chain of `||` or `&&`.
- ImpossibleSizeCheck reports `x.size() >= 0` and `x.size() < 0` (or `length()`) in the condition of an `if`, `while`, `for`, ternary or elvis. Assertions and Spock conditions are left alone: tests write `result.size() >= 0` on purpose to check only that a call returns.
- CaseConvertedComparison reports `s.toLowerCase() == 'Text'` with an uppercase letter in the string, or `toUpperCase()` with a lowercase one, by `==`, `!=` or `equals`.
- JenkinsEnvBooleanComparison reports `env.NAME == true` or `!=` with a boolean: Jenkins keeps environment variables as strings, so the comparison is always false (or true).

## 0.30.5 (2026-11-20)

### Fixed

- A closure parameter whose default is a call with arguments now parses, as Groovy 2.4, 3 and 4 read it: `{ y = f(1, 2) -> y }`, `{ x, y = helper(1, 2) -> x }`. Only empty parentheses parsed before, and `{ y = f(a) -> y }` was read as a closure body passing a lambda `(a) -> y` to `f`. ([#287](https://github.com/costajohnt/groovyfmt/issues/287))
- Jenkins lint rules no longer report these forms, which the Declarative Pipeline validator accepts: a bare-word axis name, `name compiler` (JenkinsMatrixAxes); a parenthesized literal or a negative number in an environment concatenation, `C = ('a') + "${A}"`, `Y = 'y' + -3`, and a declaration of several variables, `def A = 'a', B = 'b'` (JenkinsEnvironmentEntry); a parenthesized stage name, `stage(('S'))` (JenkinsStageName); and `this.`-qualified sections and steps, `this.agent any`, `this.stage('Build') { }` (JenkinsMissingSection, JenkinsUnknownSection, JenkinsStatementOutsideSection). ([#287](https://github.com/costajohnt/groovyfmt/issues/287))
- A directory walk leaves out a `Jenkinsfile.*`-style name that holds a Dockerfile, one whose first line past blank lines and `#` comments starts with `FROM ` or `ARG ` (`Dockerfile.jenkins`), and a FreeMarker template, by its `.ftl` suffix or a `<#` tag on a line that doesn't parse. `--syntax .` reported them as unparseable. ([#287](https://github.com/costajohnt/groovyfmt/issues/287))

## 0.30.4 (2026-11-20)

### Fixed

- A closure whose first parameter has a generic or array type or a default, followed by more parameters, now parses as a closure with those parameters, as Groovy 2.4, 3 and 4 read it: `{ Map<String, Integer> m, int n -> m }` and `{ String m = 'x', int n -> m }`. They were read as a declaration `Map<String, Integer> m, int` and a lambda `n -> m`, so lint rules saw the wrong tree, and a parameter list over several lines indented its closure's body as a lambda's. ([#283](https://github.com/costajohnt/groovyfmt/issues/283))
- An anonymous class body with more than about 1,000 field declarations stays a class body. It used to be read as a closure, which failed with "a method can't be declared in a closure or block". The limit is now about 32,000. ([#283](https://github.com/costajohnt/groovyfmt/issues/283))

## 0.30.3 (2026-11-20)

### Fixed

- A file with many unclosed `/*` block comments now fails to parse in linear time. Each unclosed `/*` used to scan to the end of the file, so 4,000 of them took over 20 times as long as 1,000. The first unclosed `/*` now takes the rest of the file as one error, reported as `unexpected /*…` at that comment. ([#278](https://github.com/costajohnt/groovyfmt/issues/278))
- A generic record, `record MapTransform<T>(Class<T> type, Closure<?> transformer) {}`, now parses, as in Groovy 4. ([#281](https://github.com/costajohnt/groovyfmt/issues/281))
- An anonymous class body stays a class body when it holds an initialized field, then a field initialized with a cast, then a method, one per line: `new Object() {` then `int r = 1`, `String c = (String) 's'` and `def f() { c }`. It used to be read as a closure, which failed with "a method can't be declared in a closure or block". ([#281](https://github.com/costajohnt/groovyfmt/issues/281))

## 0.30.2 (2026-11-20)

### Changed

- The Gradle plugin declares configuration cache compatibility on the Gradle Plugin Portal. It already worked with the configuration cache; its tests run with `--configuration-cache`.

### Fixed

- Five more parenthesized command call forms that Groovy 3 and 4 accept now parse: `(a b = c)` (`a(b = c)`), an unspaced ternary or elvis `(a b?c:d)`, a safe index with an operator `(a l?[0] - c)`, and a comment, a line break or a backslash continuation before the operator, `(a b /* c */ - d)` and `(a b` then `- c)`. A lambda whose parameter has a default, `(String s = 'x') -> s`, stays a lambda. ([#261](https://github.com/costajohnt/groovyfmt/issues/261))
- Two hard links to one file in the same run are now one file: it is formatted, checked and linted once, under the first name in walk order, where both names went to different workers at once and one of them could fail with "file changed while formatting". This is unix only; on Windows std can't yet tell hard links apart. ([#272](https://github.com/costajohnt/groovyfmt/issues/272))

## 0.30.1 (2026-11-19)

### Added

- The Gradle plugin has a README, `gradle-plugin/README.md`, with its `plugins { }` line, tasks and options, and it is the plugin's website on the Gradle Plugin Portal.

### Fixed

- `in` and `as` in a parenthesized command call's argument now parse the way Groovy 3 and 4 read them: `(a b in l)` is `a(b in l)` and `if (a b as int)` is `a(b as int)`, where groovyfmt read `a(b).in(l)` and `a(b).as(int)`. Formatting output was unaffected, but lint rules saw the wrong tree. ([#261](https://github.com/costajohnt/groovyfmt/issues/261))

## 0.30.0 (2026-11-19)

### Added

- A Docker image, `ghcr.io/costajohnt/groovyfmt`, for linux/amd64 and linux/arm64, is published with each release, starting with 0.29.0: `docker run --rm -v "$PWD:/src" -w /src ghcr.io/costajohnt/groovyfmt --check`.

### Changed

- `--lint`, `--lint --fix` and the language server's diagnostics and code actions read and parse each Gradle wrapper file and each nearby `.gradle` script once while it stays the same on disk, not again for every build script that needs them. On a build of 400 subprojects under a 1 MB root `build.gradle`, `--lint` went from 20 s to 1.1 s and `--lint --fix --diff` from 101 s to 2.1 s; results are unchanged.

### Fixed

- The language server's diagnostics now match `--lint`: with `gradle_compile_replacement` set, a `compile` dependency's GradleRemovedConfiguration message names the configured replacement, where the editor showed the generic message. The command line, `--lint --fix`, the editor's diagnostics and its code actions now share one lint pipeline, so they can't drift apart again.
- Ten forms of valid Groovy that failed to parse, so the whole file was skipped, now parse ([#256](https://github.com/costajohnt/groovyfmt/issues/256)):
  - a command call whose first argument is a spread, attribute, method pointer or method reference path followed by a comma: `areEqualSets games*.name, [a, b]`, `foo q.@b, 1`, `foo a.&b, 1`, `foo a::b, 1`;
  - a dollar-slashy string ending in a slash: `$/a//$` (the value `a/`);
  - the Groovy 2.4 and 3 ternary whose first branch is a list with a call or property after it, `a?[b].c():d` (Groovy 4 code reads `?[` as a safe index as before);
  - a generic or array typed declaration with a value on a later name: `List<String> a, b = null`;
  - a command call with one plain or subscripted argument as an `if` or `while` condition: `if (a.b c[0])`, `while (a.b c)`;
  - `in` as a local variable's name: `final InputStream in` then `in = x`;
  - an empty index on `null` or a number: `return null[]`;
  - a quoted annotation member name with a default: `String[] 'default'() default []`;
  - a line break before `[` or `(` inside parentheses or brackets, which Groovy reads as an index or call: `f(a.x` then `[0])`, `[ []` then `[1], ]` (`[][[1]]`);
  - a slashy string over several lines at the start of a statement, `/ *` then ` * text` then `/`, when its closing `/` ends the line.
- A command call in parentheses, such as an `if` or `while` condition, now parses with any expression as its first argument, not only a name, call or subscript: `if (a.b c[0] - n)`, `if (a.b c[0].x)`, `while (a.b c - 1)` (Groovy 3 and 4). ([#256](https://github.com/costajohnt/groovyfmt/issues/256))
- GradleLeftShiftTask is quiet when the nearest Gradle wrapper pins a version below 5.0, which still has `task name << { }`, as GradleRemovedConfiguration is below 7.0; with no wrapper it still reports (gradle-liquibase-plugin under a 2.2 wrapper, springfox under 4.6). ([#256](https://github.com/costajohnt/groovyfmt/issues/256))
- UnusedPrivateMethod no longer reports a private operator method whose operator the class uses: `private void leftShift(x)` called as `this << x`, `plus` through `+` (mcolletta/mircomp's `FactorOracle.groovy`). ([#256](https://github.com/costajohnt/groovyfmt/issues/256))
- SpockBlockOrder and the other Spock rules no longer treat a class with JUnit `@Test` methods as a spec because its file imports from Spock and its base class is declared elsewhere (Gradle's `EclipseClasspathIntegrationTest`). ([#256](https://github.com/costajohnt/groovyfmt/issues/256))

## 0.29.0 (2026-11-18)

### Fixed

- `--lines` and editor range formatting handle files with classic Mac line endings (a lone CR): the lines are reindented and the line endings kept, where the whole file was one line and the last CR became a LF.
- In a file starting with a UTF-8 BOM, lint and syntax columns on line 1 no longer count the BOM, and `--lint --fix` removes an unused import on line 1 (the BOM stays).
- File names and paths that aren't UTF-8 (a Latin-1 name from `xargs`) no longer crash the argument parser, and such a file is formatted and linted instead of skipped. `--config=`, `--stdin-filepath=` and `--write-baseline=` take such a path too. Such a file isn't recorded in a baseline (`--write-baseline` warns), so two names that differ only in bytes that aren't UTF-8 can't share an entry.
- A `.groovyfmt.toml` in a git repository that is a symlink must point inside the repository (for a submodule, the superproject), so a committed link can't read a file elsewhere. A config above the one that governs a file, read only for its `exclude`, is passed over when its link leads out (a dotfiles repository at home linking into a Nix store). A config file is read with the same 10 MB cap as a source file; `--config` still reads a pipe.
- A `[lint]` rule name groovyfmt doesn't know is a warning and is ignored, so a config written for a newer version works with an older one. A name close to a known rule (`UnusedImports`, `unused_import`) is still an error that suggests the rule, and with `--strict` any unknown name is an error.
- A command call on a dotted name as an argument list's first argument, with a name as its first argument, parses: `l.add(sc.process awFile, 'x')`, which Groovy 3 and 4 read as `l.add(sc.process(awFile, 'x'))` (Groovy 2.4 rejects it); it failed with "unexpected `awFile` in an argument list" and the whole file was skipped (PieKing1215/InvMove's `neoforge/build.gradle`). The bare-name form, `l.add(f awFile, 'x')`, already parsed. ([#248](https://github.com/costajohnt/groovyfmt/issues/248))
- GradleRemovedApi no longer reports reading a removed convention property that the script tests for with `hasProperty`: `if (!project.hasProperty('mainClassName')) { return }` then `mainClass = project.mainClassName` reads an extra property the subprojects set (`ext.mainClassName = 'x.Y'`), which Gradle 9.9.1 resolves (stackitcloud/stackit-sdk-java's `build.gradle`). Setting the tested name is still reported. ([#248](https://github.com/costajohnt/groovyfmt/issues/248))
- GradleRemovedApi reports, under a wrapper pinning Gradle 9 or later, an import (static too) of an `org.gradle.util` class Gradle 9.0 removed: `ClosureBackedAction`, `CollectionUtils`, `ConfigureUtil`, `DistributionLocator`, `GFileUtils`, `GUtil`, `NameMatcher`, `NameValidator`, `RelativePathUtil`, `SingleMessageLogger`, `TextUtil`, `VersionNumber` and `WrapUtil`. Each import builds on Gradle 8.14.4 and fails on 9.9.1 with "unable to resolve class"; `GradleVersion`, `Path` and `Configurable` remain (Aiven-Open/transforms-for-apache-kafka-connect's `build.gradle`). ([#248](https://github.com/costajohnt/groovyfmt/issues/248))

- A file of deeply nested GStrings no longer crashes groovyfmt: `pipeline { x = "` followed by tens of thousands of `${"` overflowed the stack in the parser's lookahead, which aborted the process and lost every file's results. Files with many unclosed `pipeline {`, `f(` or `@A(` openings, or with slashy strings holding `{` or `'` (`pipeline { x = /{/ }`, `foo (/'/)`), no longer take time quadratic in their length to parse (8,000 such lines took 3 to 7 seconds); the lookahead now stops after a fixed number of steps. No parse changes on the test corpus.

### Changed

- `--explain GradleRemovedApi` says the rule is partly fixed automatically, and its description names the classes Groovy 4 moved.
- The release workflow downloads only the build artifacts each job publishes, and the VS Code extension build runs `npm ci --ignore-scripts`.
- README: a before/after example, a Gradle 9 lint example, the current rule count and the full `--fix` scope.

## 0.28.0 (2026-11-18)

### Added

- GradleRemovedApi reports, under a wrapper pinning Gradle 9 or later, the classes Groovy 4 moved out of `groovy.util`: a bare `XmlSlurper`, `XmlParser` or `FileNameFinder`, which found `groovy.util`'s through Groovy's default imports, and `groovy.util.XmlSlurper` or `groovy.util.slurpersupport.GPathResult` in an import or a qualified name. Gradle 9.0 runs scripts with Groovy 4, so they fail with "unable to resolve class XmlSlurper" (checked with Gradle 9.9.1). `--fix` adds `import groovy.xml.XmlSlurper` (`groovy.ant.FileNameFinder`) after the script's imports, or before its first statement, and rewrites `groovy.util` in an import or qualified name; the new names are in Groovy 3, so the fixed script also builds on Gradle 8.14.4. A name the script imports or declares a class of is left alone (Contrast-Security-OSS/mcp-contrast's `buildSrc/build.gradle`, hmcts/nfdiv-ccd-case-migration's `gradle/suppress.gradle`). ([#245](https://github.com/costajohnt/groovyfmt/issues/245))

### Fixed

- GradleRemovedApi reports more Gradle 9.0 removals under a wrapper pinning 9 or later, each checked to build on Gradle 8.14.4 and fail on 9.9.1, with replacements that build on both ([#245](https://github.com/costajohnt/groovyfmt/issues/245)):
  - a removed convention property set in `java { }` other than `sourceCompatibility` and `targetCompatibility` (`java { archivesBaseName = x }`), in a plugin callback (`pluginManager.withPlugin('java-base') { sourceCompatibility = 8 }`, `plugins.withId`, `plugins.withType`), or `archivesBaseName` in an archive task's block (`jar { }`, `tasks.jar { }`), all of which fall through to the project; reading one in `withPlugin` or `withId` too
  - `exec { }` and `javaexec { }` in a settings or init script, not only a build script
  - a report's `destination` set (`html.destination = file(x)`, `xml.destination file(x)`); use `outputLocation`
  - a copy spec's `fileMode` and `dirMode` in a Copy, Sync or archive task, `copy { }`, `sync { }`, or a child `from(x) { }` or `into(x) { }` in one of those or a distribution's `contents { }`; use `filePermissions { unix(...) }` and `dirPermissions { unix(...) }`
  - the IDEA module's `testSourceDirs` and `testResourceDirs`; use `testSources.from(...)` and `testResources.from(...)`

## 0.27.1 (2026-11-18)

### Fixed

- A directory walk leaves out a `.gsh` GLSL shader with blank lines or `//` or `/* */` comments (a license header) above its `#version` directive, as it did one starting with `#version`; such files were read as Groovy and skipped with "unexpected `#` at the top level" (Bixilon/Minosoft's `particle.gsh`). ([#236](https://github.com/costajohnt/groovyfmt/issues/236))
- UnusedPrivateMethod no longer reports a method at the top level of a `.gradle` script whose name another `.gradle` script of the project mentions. A build script's methods are its project's, so a subproject calls them as `rootProject.generateVersionCode(1)`, `project(':').f()`, `parent.f()` or bare, also when they are `private` (AnExplorer; checked with Gradle 9.9.1). A Gradle build outside git and with no config file now counts as one project, from its `settings.gradle`, so UnusedPrivateMethod and UnusedPrivateField search its other files for every member, as they do in a git checkout. ([#237](https://github.com/costajohnt/groovyfmt/issues/237))
- GradleRemovedApi also reports reading a project property the plugin conventions made, under a wrapper pinning Gradle 9 or later: `project.libsDirName`, `"${project.archivesBaseName}"`, or a bare `sourceCompatibility` at the top level, in `allprojects`, `subprojects`, `project` or `afterEvaluate`, or in an untyped task's block or its `doLast { }`, which Gradle 9.0 and 9.9.1 fail with "Could not get unknown property". The read-only `docsDir`, `testResultsDir`, `testReportDir`, `applicationDistribution`, `webAppDir`, `deploymentDescriptor` and `projectReportDir` count too, and `libsDir` and `distsDir`, gone since Gradle 7.0, are reported under no wrapper or one pinning 7 or later (jPOS's `listJars` task). Not in a typed task's block, an extension's block, a script method or a class, nor a name the script or a script above it makes an extra property of or a `gradle.properties` sets. ([#237](https://github.com/costajohnt/groovyfmt/issues/237))
- GradleRemovedConfiguration and GradleRemovedApi no longer report `compile` (or `runtime`, `testCompile`, `testRuntime`) in a subproject when a `.gradle` script in its directory or one above it, up to the build's root, declares that configuration for every project: `allprojects { configurations { compile { } } }`, `subprojects { configurations { compile } }`, or `configurations.create('compile')` in either block. Gradle 9.9.1 builds such a project (corretto-11's installers, 31 reports). GradleRemovedApi's `configurations.compile` is also quiet now in a script applied with `apply from:` by one that declares the configuration, as GradleRemovedConfiguration was since #217. A root script's own `configurations { compile }`, which makes it only for the root project, still leaves a subproject's use reported. ([#241](https://github.com/costajohnt/groovyfmt/issues/241))
- `--syntax` reports a line ending in type arguments after a dot, `type = LibraryType.<LIBRARY_TYPE>` in a template build script, which Groovy 2.4, 3 and 4 reject; the grammar read the next line's first name as the member, joining the lines, and the formatter indented the statements after it as a staircase. Such a file is now skipped by the formatter, as one that fails to parse is. `A.<T>name` on one line is left alone (Tencent-TDS ovCompose). ([#241](https://github.com/costajohnt/groovyfmt/issues/241))
- GradleRemovedConfiguration reports, and `--fix` renames, only the project's own `dependencies { }`: at the top level or in `allprojects`, `subprojects`, `project`, `configure` or `afterEvaluate`, or a plugin callback (`plugins.withType(JavaPlugin) { }`, `withPlugin`, `withId`). A `dependencies { }` inside another block is something else's: NeoGradle's `runs { configureEach { dependencies { runtime project.configurations.libraries } } }` has only `runtime`, and `--fix` made it `runtimeOnly`, which fails with "Could not find method runtimeOnly()" (modeled on Gradle 8.14.4; LDLib2, the older NeoForge MDK template). ([#242](https://github.com/costajohnt/groovyfmt/issues/242))
- A directory walk leaves out a `.gsh` GLSL shader that starts with `#include`, `#define`, `#ifdef`, `#ifndef` or `#extension` (after any comments), as it did one starting with `#version`; a Veil shader starting with `#include veil:camera` was read as Groovy and failed `--syntax` (MinecraftFoundFootage's `pbr.gsh`). ([#242](https://github.com/costajohnt/groovyfmt/issues/242))

## 0.27.0 (2026-11-18)

### Fixed

- More constructs parse, as Groovy reads them; files with one were skipped ([#230](https://github.com/costajohnt/groovyfmt/issues/230)). A command call whose argument is a call, as an argument list's first argument: `shadow(implementation project(":lib"))` is `shadow(implementation(project(":lib")))`, and in `f(g h(1), 2)` the `2` is `g`'s (Groovy 3 and 4; Anvil-Dev/AnvilLib and paynow-gg/minecraft-plugin build scripts). A braceless `if` body that is a command call on an operator expression, `if (c) o.f a - b` then `else` on the next line, `o.f(a - b)` (Groovy 2.4, 3 and 4); without the `else` the line still reads as two statements. A command call on a parenthesized first argument inside parentheses, `(Integer.parseInt(sep), 16) as char`, which Groovy 3 and 4 read as `Integer.parseInt((sep), 16)`; `(a(b))` stays a call. The grammar pin moves to tree-sitter-groovy b40170a.
- A backslash line continuation inside a single- or double-quoted string parses in a file with CRLF line endings, `'a,\` then `b'`, as it did with LF; Groovy 2.4, 3 and 4 accept it. Such files were skipped, with the error misreported at line 1 (GaryMilne/Hubitat-TileBuilder's `Tile_Builder_Parent.groovy`). The grammar pin moves to tree-sitter-groovy f510125. ([#235](https://github.com/costajohnt/groovyfmt/issues/235))
- `--syntax` reports a method declared in a closure or block, `{ def f(n) { n } }` or `if (x) { String g() { } }`, which the grammar takes and Groovy 2.4, 3 and 4 reject (FileBot's `preset_calibre.groovy`). A declaration Groovy 3 and 4 read as a command call or an expression is left alone: `foo bar() { }` with a lowercase type, or a qualified, generic or array type. So is a method directly in another method's or a constructor's body, where the grammar puts some valid ones (an enum constant with arguments and a body, `A(1) { }`, a nested record with modifiers), and anything in a file that fails to parse. Such files are still formatted. ([#235](https://github.com/costajohnt/groovyfmt/issues/235))

## 0.26.0 (2026-11-18)

### Fixed
- More constructs parse, as Groovy reads them; files with one were skipped ([#226](https://github.com/costajohnt/groovyfmt/issues/226)). A spread argument after a command call's first argument, `commandLine 'gradlew', *args` (Groovy 3 and 4; ballerina-platform's `ballerina-tests/build.gradle`, libsignal's Android `build.gradle`). An elvis as the first of several command-call arguments, `commandLine python ?: 'python3', 'x.py'` (Groovy 2.4, 3 and 4). A line break inside a declaration's type arguments, after a `,` or the `<`: `B<String,` then `Integer> b = null`; only a declaration may follow the `>`, so a comparison across lines is left alone. A typed closure parameter whose default is a call with empty parentheses, `{ File f = d() -> if (f) { 1 } }`, which Groovy 2.4, 3 and 4 read as the parameter's default and the grammar read as a declaration holding a lambda. The grammar pin moves to tree-sitter-groovy 0efd7b9.
- `--syntax` also reports two more things the grammar takes but Groovy 2.4, 3 and 4 reject: a backslash in a quoted string that starts no escape, `'a\d+'` (write `'a\\d+'` or `/a\d+/`), and a `$` in a double-quoted string that starts no name or `${`, `"$[x]"`, `"cost: $5"`, `"a$"` (write `\$`), which takes in the `$(` reported before. Such files are still formatted. ([#226](https://github.com/costajohnt/groovyfmt/issues/226))
### Added
- NegatedInCheck (on by default) reports `!x in xs`. `!` binds tighter than `in`, so Groovy 2.4, 3 and 4 all read it as `(!x) in xs`, asking whether `true` or `false` is in `xs`: `if (!manager.session.getClass().simpleName in ['JpaSession', 'HibernateSession'])` in apache/grails-core's PersistenceEventListenerSpec is never true. Write `!(x in xs)`, or `x !in xs` on Groovy 3 and later. ([#230](https://github.com/costajohnt/groovyfmt/issues/230))
- `--syntax` reports a dotted map key or named argument, `[a: 1, b.c: 2]` or `f(b.c: 2)`, which the grammar takes and Groovy 2.4, 3 and 4 reject (stubborn-sh/stubborn-contract). Quote it or put it in parentheses. ([#230](https://github.com/costajohnt/groovyfmt/issues/230))
### Changed
- StringLeftShiftDiscarded reports a script's top-level `s << x` too, unless it is the script's last statement, whose value is the script's result. ([#230](https://github.com/costajohnt/groovyfmt/issues/230))
- StringLeftShiftDiscarded's message no longer offers `s += ...` as the fix: it says the statement has no effect and offers a StringBuilder or `+=`, either of which changes what later code reading `s` gets. In orbisgis/geoclimate a plain `+=` would have built broken SQL from a string later joined to others. ([#229](https://github.com/costajohnt/groovyfmt/issues/229))
- GradleRemovedConfiguration no longer reports `compile`, `runtime`, `testCompile` or `testRuntime` when nothing shows a Java plugin may be there: neither the script nor another `.gradle` script in its directory or one above it, up to the build's root, applies one or a script (`apply from:`), and the script declares no dependency in a configuration they make (`implementation`, `api`, ...). Then a plugin from elsewhere made the configuration, as tudortimi/gradle-hdvl's SystemVerilog and SVUnit plugins make `compile` and `testCompile`. A subproject whose parent applies java (`subprojects { apply plugin: 'java' }`) is still reported. The Grails Gradle plugins (`org.grails.grails-core`, `-web`, `-plugin`) count as Java plugins, since they apply Groovy's, so `--fix` renames `testCompile` in a Grails build. ([#230](https://github.com/costajohnt/groovyfmt/issues/230))
- GradleRemovedApi no longer reports `sourceCompatibility` or `targetCompatibility` set in `configure([tasks.compileJava]) { }`, which configures tasks, not the project: `configure` counts as the project only when its argument names one (`subprojects`, `project(':a')`, `rootProject`). ([#230](https://github.com/costajohnt/groovyfmt/issues/230))
- A directory walk leaves out a `.gsh` whose first line is a `#version` directive: a GLSL geometry shader, not a Groovy shell script (DimDoors, Severed-Chains-Android). ([#230](https://github.com/costajohnt/groovyfmt/issues/230))

## 0.25.0 (2026-11-18)

### Added

- StringLeftShiftDiscarded (on by default) reports `s << x` as a statement on a local String. On a String, Groovy's `<<` returns a new StringBuffer and leaves the String unchanged, so `def notFound = ''` followed by `notFound << "missing: $name"` in a loop collects nothing, and a check that tests `notFound` afterwards can never fail (groovy-eclipse's `OrganizeImportsTestSuite`). Reported only for a local declared `String` or with a plain string literal and never assigned anything else, and only where the statement's value goes nowhere: not the last statement of a closure (one passed to `.each { }` and the like aside) or of a method that isn't `void`. Report only. ([#212](https://github.com/costajohnt/groovyfmt/issues/212))

### Changed

- SpockUnassertedCondition reports a property read on a plain path nested where a comparison is reported, alone or under `!`, `&&`, `||`: `snapshots[0].terminal` or `!snapshots[1].initial` in a `.each { }` in a `then:` block (javers), `x.ok` in an `if`. Spock 2.4 drops these as it drops a nested comparison. The path holds only names, properties and indexes that are literals or names, so a read with a call in it (`f().ok`, `xs[i + 1].ok`) is left alone, as are an assignment, a bare name and a read inside a `try`, which may be waiting for it to throw (`try { bean.missing; assert false } catch (MissingPropertyException e) { }`, a Geb `page.requiredDiv`). `isClosed` joins the predicate calls (`!cursor.isClosed()`, mongo-java-driver). ([#212](https://github.com/costajohnt/groovyfmt/issues/212))
- GradleRemovedApi reports `exec { }` and `javaexec { }` called on the project or build script (bare in a task action, a script method or at the top level, `exec({ })`, `project.exec { }`, `rootProject.javaexec { }`) and `main` set on a JavaExec task (`tasks.register('x', JavaExec) { main = 'a.B' }`, `task x(type: JavaExec)`, `tasks.withType(JavaExec)`, `bootRun { }`), under a wrapper pinning Gradle 9 or later: Gradle 9.0 removed them, and the build fails with "Could not find method exec()" or "Could not set unknown property 'main'". Each was checked to work under Gradle 8.8 and fail under 9.0.0 and 9.9.1. Left alone: ExecOperations and `providers.exec`, which still work there, an Exec task, a call inside a class, and a script that defines its own `exec`. Report only. ([#222](https://github.com/costajohnt/groovyfmt/issues/222))

### Fixed

- A directory walk no longer drops a pipeline named `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `Jenkinsfile<Name>`, `*-Jenkinsfile`, `*_Jenkinsfile` or `*.jenkins` that doesn't parse: `--syntax`, `--check` and `--strict` report it, as they do a `Jenkinsfile`, so a CI run catches a broken `Jenkinsfile_deploy`. One that reads as something other than Groovy is still left out without a word: a hidden file (a `.jenkins` marker), a first line that is a `#!` for another program, or a syntax error on a line starting with `#` (a `Dockerfile.jenkins`) or a template tag (`{%`, `{#`, `<%`, `{{#`, `{{/`). ([#222](https://github.com/costajohnt/groovyfmt/issues/222))
- JenkinsEnvironmentEntry no longer reports a declaration in `environment { }`, `def KEY = "value"` or `String KEY = 'value'`: Declarative's ModelParser reads it as `KEY = value` (it is a BinaryExpression with `=`), and its key and value are checked as for one. A declaration without a value or of several variables is still reported. ([#222](https://github.com/costajohnt/groovyfmt/issues/222))
- GradleRemovedApi no longer reports `configurations.compile` (or another removed configuration) inside an `if` or `?:` that checks for it first, `if (configurations.hasProperty('compile'))` or `configurations.findByName('runtime') ? ... : ...`, which a Gradle without it never evaluates. ([#222](https://github.com/costajohnt/groovyfmt/issues/222))
- More constructs parse, as Groovy reads them; files with one were skipped ([#222](https://github.com/costajohnt/groovyfmt/issues/222)). A declaration with modifiers and no type at a script's top level or in a block, `private static final X = 1`, `static final Y = 2`, `private z = 3`, `final static M = 2`, a dynamically typed local variable in Groovy 2.4, 3 and 4 (eclipse.platform.releng.aggregator's jenkinsfiles); `final` may also lead the typed form, `final static long N = 1`. An argument list on the line after a list element, `[ buildDiscarder` then `(logRotator(...)) ]`, a call in Groovy 2.4, 3 and 4 since a line break ends nothing inside a list (lsst-ts/ts_jenkins_shared_library); a statement or a closure body still ends at the line. A typed closure parameter named `in`, `{ InputStream in -> }` (Groovy 3 and 4). The grammar pin moves to tree-sitter-groovy 1d8e433.
- `--syntax` also reports three more constructs the grammar takes but Groovy 2.4, 3 and 4 reject: a second `package` statement, `$(` in a double-quoted string (`"a $(uname) b"`; Groovy wants `${...}` or `\$`), and a command call as a `return` value, `return readJSON text: x`, which the grammar reads as `return readJSON` and a label. Such files are still formatted. ([#222](https://github.com/costajohnt/groovyfmt/issues/222))

## 0.24.0 (2026-11-18)

### Changed

- GradleRemovedApi reports setting a project property that Gradle 9.0 removed with the plugin conventions, under a wrapper pinning Gradle 9 or later: `sourceCompatibility = 11` or `mainClassName = 'a.B'` at the top level fails there with "Could not set unknown property". Covered: `sourceCompatibility`, `targetCompatibility`, `docsDirName`, `testResultsDirName` and `testReportDirName` (use `java { }`), `archivesBaseName`, `distsDirName` and `libsDirName` (use `base { }`), `mainClassName` (use `application { mainClass = ... }`), `applicationName`, `applicationDefaultJvmArgs` and `executableDir` (use `application { }`), `webAppDirName`, `appDirName`, `libDirName` and `projectReportDirName`. Reported at the top level, in `allprojects`, `subprojects`, `project`, `configure` and `afterEvaluate`, and for `mainClassName` in `application { }` and `archivesBaseName` in `base { }`, which fall through to the project too; not in `java { }`, `application { }` or a task's block where the new forms live, nor when the script makes the name an extra property or a `gradle.properties` sets it. Each was checked to work under Gradle 8.14.4 and fail under 9.0.0 and 9.9.1. Report only. ([#218](https://github.com/costajohnt/groovyfmt/issues/218))
- SpockUnassertedCondition reports a condition in a `.each { }` (or another closure that drops its value) inside a `with { }` or `verifyAll { }`, a condition in Groovy's `it.with { }` inside a `.each { }` or an `if`, and a predicate called without parentheses (`it.startsWith "y"`) where a nested one is reported. Spock 2.4 asserts none of these. It still asserts, and the rule leaves alone, an `if` or loop inside `with { }` or `verifyAll { }`, a top-level `x.with { }`, and Spock's own `with(it) { }` or `verifyAll { }` inside a `.each { }`. ([#218](https://github.com/costajohnt/groovyfmt/issues/218))

### Fixed

- More constructs parse, as Groovy reads them; files with one were skipped ([#217](https://github.com/costajohnt/groovyfmt/issues/217)). A command call on a quoted name in an argument list or parentheses, `f("foo" 1)` (`f(foo(1))`), `("foo" 1).bar`, and a name or quoted name after the last argument of a command call in an argument list, `f(a 1 b)` or `f("a" 1 "b")` (`f(a(1).b)`), as in parentheses (Groovy 3 and 4). A slashy string at the start of a file or line with a backslash line continuation, `/abc \` then ` x/` (Groovy 2.4, 3 and 4); after a statement, `def y = 1` then such a slashy had been read as division across the lines and is now the string. JSR 308 type annotations on a wildcard and its bound, `List<@A ? extends @B Object>`, a catch parameter, `catch (@A Exception e)`, a `throws` type, `throws @A IOException`, a cast type, `(@A String) e`, and array dimensions, `String @A [] s`, `new String @A [1]` (Groovy 3 and 4); `throws @A IOException` had been read as several statements and is now the method. `def final` on closure parameters, `{ def final int x, def final idx -> }` (Groovy 2.4, 3 and 4). A call whose parentheses are a lambda's parameters with no space before them, `foo.bar(String s) -> { s }` (Groovy 3 and 4), as with a space. Explicit type arguments after `*.` and `?.`, `l*.<String>m()`, `l?.<String>m()` (Groovy 2.4, 3 and 4). The grammar pin moves to tree-sitter-groovy 787ed6e.
- GradleRemovedConfiguration no longer reports a configuration that a script applying the file declares: `build.gradle` declares `configurations { testCompile }` and runs `apply from: 'dependencies.gradle'`, which uses `testCompile` (opencms-core). The applying scripts are the `.gradle` files in the file's directory and those above it up to the build's root (`settings.gradle` or `.git`), with the target a plain path relative to the applying script; a URL, an interpolated name or a missing file changes nothing. ([#217](https://github.com/costajohnt/groovyfmt/issues/217))
- More constructs parse, as Groovy 2.4, 3 and 4 read them; files with one were skipped ([#218](https://github.com/costajohnt/groovyfmt/issues/218)). A braceless `if` body that is a command call whose one argument is a call, before `else`: `if (b)` then `p.accept f(t())` then `else`, also `accept f([1])` and the one-line form (`p.accept(f(t()))`, plast-lab/doop). Comments may sit between the body and `else`. `p.accept f(c)` there had been read as a method declaration. A command call as a declaration's or assignment's value continued with a backslash onto named arguments on the following lines, `def r = sh \` then `script: "x",` then `returnStatus: true` (llvm-zorg). The grammar pin moves to tree-sitter-groovy fbf6ed0.
- `--syntax` also reports a shebang (`#!`) after the first line, as after a license comment (apache/ctakes, grails-core's `renameFiles.groovy`): the grammar takes it, but Groovy 2.4, 3 and 4 reject it. Such files are still formatted. A primitive type name as a closure parameter's name, `{ char -> }`, which Groovy also rejects, is not reported: where the grammar misreads a valid declaration the name can land on `int` or `boolean`, and checking it reported valid files. ([#218](https://github.com/costajohnt/groovyfmt/issues/218))

## 0.23.0 (2026-11-17)

### Changed

- SpockUnassertedCondition also reports a predicate call nested the same way, alone or under `!`, `&&` and `||`: `contains`, `containsAll`, `containsKey`, `containsValue`, `endsWith`, `equals`, `equalsIgnoreCase`, `hasErrors`, `hasNext`, `isAssignableFrom`, `isEmpty`, `isPresent`, `matches` or `startsWith` on a receiver, as in `if (valid) { r.items.contains(42) }` or `xs.each { !it.isEmpty() }`. Spock 2.4 drops these like a nested comparison. Only these side-effect-free names are reported, not a bare call (`contains(x)` may be a spec helper that asserts) or a call in an assertion chain such as `assertThat(s).contains(x)`. ([#207](https://github.com/costajohnt/groovyfmt/issues/207))

### Fixed

- `--lint --fix` no longer breaks a script on Groovy 3 and 4 by removing the `;` after a top-level type-like name followed by a call on the next line. Groovy 3 and 4 read `FOO` then `bar()` as the method declaration `FOO bar()`, an error without a body, and `FOO` then `bar(x) { x }` as a new method instead of a call with a closure; Groovy 2.4 reads two statements. UnnecessarySemicolon no longer reports such a `;`: after a name whose last part is capitalized (`FOO`, `a.B`, `java.util.List`), with or without type arguments or `[]`, before a statement starting with a name or string and `(`. The fix's safety check also refuses any fix that leaves such a pair joined where the input had none, as removing an import line between them would. Checked with Groovy 2.4.21, 3.0.25 and 4.0.24. ([#211](https://github.com/costajohnt/groovyfmt/issues/211))
- A directory walk takes an extensionless pipeline named `Jenkinsfile` followed by a capitalized name, such as corda's `JenkinsfileSnykScan` or aqa-tests' `JenkinsfileBase`, when it parses, as it does `Jenkinsfile_k8s`; named on the command line it is checked, where it was skipped with exit 0 (`Jenkinsfiles` and `JenkinsfileX.md` are still not taken). ([#212](https://github.com/costajohnt/groovyfmt/issues/212))
- EqualsOverloaded no longer reports an `equals` with a typed parameter annotated `@Override`, which implements a base class's own typed hook (jjwt's `@Override protected boolean equals(Jwk)`). ([#212](https://github.com/costajohnt/groovyfmt/issues/212))
- The Spock rules (SpockBlockOrder, SpockEmptyBlock, SpockDataTableColumns and SpockUnassertedCondition) check a spec whose base class is named like anything, not only `Specification` or a name ending in `Spec`. A class with block labels extending `BaseIntegrationTest` is a spec when the chain of superclasses, through the same file and then the rest of its project (as UnusedPrivateMethod reads it), reaches one; one whose chain ends at a class extending nothing is not. When neither can tell (a base from a library, no project), the class is a spec only in a file that imports from `spock.`. Specs whose base lived in another file were never checked. ([#210](https://github.com/costajohnt/groovyfmt/issues/210))
- More constructs parse, as Groovy reads them; files with one were skipped ([#209](https://github.com/costajohnt/groovyfmt/issues/209)). A command call in parentheses on a call, `(f(a) intersect b).isEmpty()` (`f(a).intersect(b)`), or with a name after its last argument, `(a intersect b)` (`a(intersect).b`), in Groovy 3 and 4. A slashy string starting with a space at the start of a line, `a | b` then `/ x / | c` as in a Spock `where:` row (Groovy 2.4, 3 and 4); without a closing `/` on that line the `/` is still division. A method reference to `class`, `foo(x, A::class)` (Groovy 3 and 4). Modifiers and annotations after `sealed` or `non-sealed`, `sealed abstract class W`, `sealed @Deprecated class W` (Groovy 4). The grammar pin moves to tree-sitter-groovy 0987c45.

## 0.22.0 (2026-11-17)

### Added

- SpockUnassertedCondition (on by default): a comparison (`==`, `<`, `instanceof`, `in`, and `!`, `&&`, `||` over them) in a feature's `then:` or `expect:` block nested in `if`/`else`, a loop, a `switch` case, `try`, `synchronized` or a closure passed to `each`, `eachWithIndex`, `reverseEach`, `forEach` or `times`. Spock asserts only top-level statements, so such a check is evaluated and dropped and can never fail (checked with Spock 2.4). Conditions inside `with { }`, `verifyAll { }`, `verifyEach`, `interaction { }`, argument constraints and `@Verify` / `@VerifyAll` helpers, which Spock asserts, are not reported. ([#203](https://github.com/costajohnt/groovyfmt/issues/203))

### Fixed

- More constructs parse, as Groovy 2.4, 3 and 4 read them; files with one were skipped ([#201](https://github.com/costajohnt/groovyfmt/issues/201)). A braceless if body that is a command call with a name argument, with `else` on the same line, `if (a) warn line else info line`, `if (a) log.warn line else log.info line`. A command call's argument continued by `?` or `?:` on the next line, `x.url isSnapshot` then `? "a"` then `: "b"`, or then `?: 2` (a sibling of [#90](https://github.com/costajohnt/groovyfmt/issues/90)); the same on a bare or safe-navigation receiver, `foo x` or `x?.url a` then `? 1 : 2`, had been read as two statements and is now the call, without changing its formatting. The grammar pin moves to tree-sitter-groovy 6b610b8.
- A directory walk enters the hidden directories projects keep CI pipelines and scripts in: `.ci`, `.jenkins`, `.github`, `.gitlab`, `.circleci`, `.buildkite`, `.pipelines` and `.azure-pipelines`. Pipelines such as eclipse-leshan/leshan's `.jenkins/*.jenkins` and checkstyle's `.ci/` scripts were never checked. Other hidden directories (`.git`, `.gradle`, `.idea`, ...) are still skipped. `--strict` now exits 1 when no Groovy file was found (unless `--changed-since` narrowed the run), so a CI job can't pass having checked nothing; it printed `would reformat 0 of 0 files` and exited 0. ([#202](https://github.com/costajohnt/groovyfmt/issues/202))

## 0.21.2 (2026-11-17)

### Fixed

- A call's trailing closure whose `{` is on the line after the call (SwingBuilder style, `def f = frame(title: 1)` then `{`) has its `{` and `}` level with the line the call starts on and its body one indent in, in both formatting modes. The `{` and `}` were indented as a continuation, one step in, and the body two. This also covers the `{` after wrapped arguments that #183 left in place. A closure inside the parentheses or a list, and a block's `{` on its own line, keep their indent. ([#198](https://github.com/costajohnt/groovyfmt/issues/198))

## 0.21.1 (2026-11-16)

### Fixed

- More constructs parse, as Groovy reads them; files with one were skipped ([#195](https://github.com/costajohnt/groovyfmt/issues/195)). A generic type as a command call's argument, `tag List<String>`, `tag List<String>, 1`, `tag 1, List<String>`, `x.tag List<String>`, `"input" List<String>` (a Spock `tags { }` DSL), `tag List<String>.class` (Groovy 3 and 4). A space before the type arguments of a closure's only parameter or of a for variable with two or more type arguments, `{ Map <String, String> e -> e }`, `for (Map <String, Integer> e : xs)` and the `in` form (Groovy 2.4, 3 and 4); with one type argument, `{ Map <String> e -> e }` had parsed as comparisons and is now the parameter too. The grammar pin moves to tree-sitter-groovy 9aa8dd1.
- A directory walk enters a source package named `out` or `target` under `src` or a `groovy` or `vars` directory, as it does for `build` (#83, #173): `src/test/groovy/org/acme/out` was skipped as build output, so its files were never checked. A project's or module's own `out/` and `target/` are still skipped, also in a repository with no build file. ([#195](https://github.com/costajohnt/groovyfmt/issues/195))

## 0.21.0 (2026-11-16)

### Fixed

- More constructs parse, as Groovy reads them; files with one were skipped ([#184](https://github.com/costajohnt/groovyfmt/issues/184)). `sealed` as a name, `def sealed = 1`, `Exception sealed = thrown()` (Groovy 2.4, 3 and 4); it stays a modifier before `class`, `interface` or `trait`. `as` and `in` as names (Groovy 3 and 4): `AssertStatement as = s`, `for (String as : xs)`, `(T) as[0]`, `as.size()`, `println as`, `println in`, and `as` or `in` alone on a line. A braceless if body that is a command call with a cast argument, followed by `else`, the Grails idiom `if (c)` then `render result as JSON` then `else`. A number as the key of a command call's named argument, `select 1:-1`, `select 1.5: 2, 3: 4`. A raw NUL byte in a string literal. A closure parameter default whose right operand nests and ends in the name before `->`, `{ a, e = x + y * g -> e }`, which had been read as a lambda `g -> e` inside the default. The grammar pin moves to tree-sitter-groovy f06202e.
- A call's trailing closure after arguments that wrap, `foo(a: 1,` then `b: 2) {`, has its body one indent past the line the call starts on and its `}` level with that line, as after arguments on one line. The body was indented from the `) {` line, two steps in, with the `}` one step in. A closure inside the parentheses keeps its indent. Both formatting modes. ([#183](https://github.com/costajohnt/groovyfmt/issues/183))
- An elvis or ternary chain that starts on the line after `=` or `(`, `def x =` then `a ? b :` / `c ? d :` / `e`, keeps all its links level with its first line, in both formatting modes. Each link after the first was one step further in (the rest of [#174](https://github.com/costajohnt/groovyfmt/issues/174)). A ternary whose middle operand is on a line of its own, and a chain that is an operand of another conditional, keep their nesting. ([#183](https://github.com/costajohnt/groovyfmt/issues/183))
- More constructs parse, as Groovy 3 and 4 read them; files with one were skipped ([#188](https://github.com/costajohnt/groovyfmt/issues/188)). A typed closure parameter named `as`, `{ List<AnnotationNode> as, String n -> as.any { it } }`, `{ String as -> as }`, also with a default, `{ String as = 1 -> as }`. `as` with a subscript as a bare or dotted receiver's argument, `println as[0]`, `foo.bar as[0], 2`. The grammar pin moves to tree-sitter-groovy 4c083d2.
- `--lint --fix` no longer makes changes that leave a program compiling but running differently, found by a whole-corpus audit with a runtime check on Groovy 2.4.21, 3.0.25 and 4.0.24 ([#192](https://github.com/costajohnt/groovyfmt/issues/192)). A file with a Hubitat `#include` line keeps its imports: the hub appends the library to the file, and the library can use any of them (hubitat-public's Tuya drivers lost `javax.crypto.Cipher`). They are still reported, and the fix checks' net from #165 refuses to remove an import from such a file. UnusedImport counts a name with a non-ASCII letter used only after `$` in a string, `"$Café.v"`, `"$Ä.SECONDS"`, also in `"""`, slashy and dollar-slashy strings; it was reported unused and removed, and the run failed with MissingPropertyException. ImportFromSamePackage and DuplicateImport no longer remove an import when another import brings in the same simple name or alias: Groovy uses the last one, so `import q.A` then `import p.A` in package p, or `import p.A`, `import q.A`, `import p.A`, switched `A` to q.A without it (also static and aliased forms). GradleSpaceAssignment no longer reports `version x` when a variable `version` is declared in a block around it, where it calls the variable and `version = x` would assign it. GradleRemovedConfiguration no longer reports or renames `compile` inside `buildscript { dependencies { } }`, nor a script that defines its own `compile` method, and GradleJcenter no longer reports a script's own `jcenter()` method. The aliased static accessor form, `import static java.lang.Runtime.getRuntime as getRT` used as `RT`, was already kept since 0.20.3.

## 0.20.3 (2026-11-16)

### Fixed

- UnusedImport no longer reports, and `--lint --fix` no longer removes, a static import of an accessor used under a property name whose first two letters are capitals: `import static a.U.getSCOPES` used as `SCOPES`, `isACTIVE` as `ACTIVE`, `setURLX` as `URLX = x`, `getHTTPHost` as `HTTPHost`. Only `scopes` was tried. Removing it made a run fail with MissingPropertyException, or in a script silently wrote a binding variable instead of calling the setter. Each name is now tried as written and with its first letter lowercased, which covers every form Groovy 2.4.21, 3.0.25 and 4.0.24 resolve (also `get_foo` as `_foo`, `getaB` as `aB`, `getÄpfel` as `äpfel`, `get$d` as `$d`, which were not tried before). UnusedPrivateMethod reads private accessors the same way, and the fix checks' net from #165 refuses to remove an import whose property name is still used. ([#181](https://github.com/costajohnt/groovyfmt/issues/181))
- UnusedVariable no longer reports the first parameter of a closure with a generic type followed by another typed parameter, `{ List<String> ctx, String m -> m }`. The grammar reads those parameters as a local declaration and a lambda; closure parameters are never reported. ([#182](https://github.com/costajohnt/groovyfmt/issues/182))
- More constructs parse, as Groovy reads them; files with one were skipped ([#114](https://github.com/costajohnt/groovyfmt/issues/114), [#179](https://github.com/costajohnt/groovyfmt/issues/179)). An array creation with two or more trailing empty dimensions, `new int[10][][]`. `!in` right before a bracket, parenthesis or brace, `1 !in[2, 3]` (Groovy 3 and 4). Attribute access with the `@` on the next line or after a space, `a*.` then `@child`. A record's compact constructor, `record Fruit(String name) { Fruit { assert name } }` (Groovy 4). A command call on a parenthesized receiver, `((int) 1 / 2) 1, 2` (`(a) 1` stays a cast). A command chain inside parentheses, `(1.plus 2 plus 3)` (Groovy 3 and 4). A closure parameter's default that ends in a name, `{ a, e = x + g -> e }`. A closure with `->` on the line of `new X()`, `new Object() { -> 3 }`, which is the new object's closure argument. A closure on the line after `new X()` where a statement may end, `def a = new Object()` then `{ int x = 1 }` or `{ }`, is now that closure argument too, as Groovy 2.4, 3 and 4 read it; it had been read as an anonymous class body. Inside parentheses or brackets it stays a class body, as Groovy reads it there. The grammar pin moves to tree-sitter-groovy f69b37a.

## 0.20.2 (2026-11-16)

### Fixed

- The grammar pin moves to tree-sitter-groovy dc23f03. Newly accepted, as Groovy reads them ([#172](https://github.com/costajohnt/groovyfmt/issues/172)): a closure on the line after `new X()`, `new Object()` then `{ -> 3 }` (a Spock `where:` row), which is the new object's closure argument in Groovy 2.4, 3 and 4 and had been read as an anonymous class body; a `{` on the arguments' line still starts one, and so does one on the next line that holds a class body inside parentheses, `foo(new Runnable()` then `{ void run() { } })`, as Groovy reads it. A command call as a call's first argument, `println(g 1)`, `parseText(readJSON file: "x")` (Groovy 3 and 4). A backslash line continuation after the comma before a named argument, `f a: 1, \` then `b: 2`. A block comment in type arguments, `Collection<? /*V*/>`. An interface method with no return type, `interface K { key() }` (Groovy 3 and 4). `return` inside `${}`, including the lazy `"${-> x; return y}"` ([#114](https://github.com/costajohnt/groovyfmt/issues/114)). Files with one were skipped.
- A directory walk enters a `build` package in a source set outside `src`, `test/groovy/org/acme/build` or `integrationTest/groovy/org/acme/build`, and a Jenkins shared library's `vars/build`, in a project with a build file. They were skipped as Gradle output, so their files were never checked; only a `build` under `src` was entered (#83, #98). A `build` under a `groovy` or `vars` directory is now source too; one beside a build file (`build`, `sub/build`) or elsewhere (`ci/build`) is still skipped. ([#173](https://github.com/costajohnt/groovyfmt/issues/173))
- A chain of elvis or ternary operators over several lines, `a ?:` / `b ?:` / `c`, keeps all its links at one continuation indent, as a chain of `||` or `+` does, in both formatting modes. Each link was indented one more step than the one before. ([#174](https://github.com/costajohnt/groovyfmt/issues/174))
- A closure's last parameter with a bare name as its default, `{ a, Map<String, String> m = h -> m }`, `{ String a = 'x', List<String> e = g -> e }`, parses, as Groovy 2.4, 3 and 4 read it: the `->` after the name is the closure's, not a lambda `h -> m` in the default. Files with one were skipped. In first position, `{ List<String> e = g -> e }` or `{ e = g -> e }`, it had parsed as a body declaring or assigning a lambda; it is now the parameter, so lint rules see the parameter and the body. Formatting of those is unchanged. A default that only ends in a name, `{ a, e = x + g -> e }`, is not covered yet. The grammar pin moves to tree-sitter-groovy 1e89f8f. ([#166](https://github.com/costajohnt/groovyfmt/issues/166))
- UnusedImport no longer reports, and `--lint --fix` no longer removes, a used import written with spaces, a line break or a comment around a dot of its name, `import java.util.concurrent. TimeUnit`, `import a.b . C`, `import static a.B. SECONDS`: the name it checked was the text after the last dot, ` TimeUnit`, which is never a use. Removing it broke compilation, or, for `a.b . C` and static imports, made a run fail with MissingPropertyException. Import names are now read from the name's identifiers, as Groovy reads them, in UnusedImport, DuplicateImport (`import a.b. C` and `import a.b.C` are duplicates), ImportFromSamePackage, UnnecessaryGroovyImport and the fix checks' net from #165, which had missed it for the same reason. Messages name the import as Groovy reads it, `[java.util.concurrent.TimeUnit]`. ([#171](https://github.com/costajohnt/groovyfmt/issues/171))

## 0.20.1 (2026-11-16)

### Fixed

- UnusedImport no longer reports, and `--lint --fix` no longer removes, an import whose class is used only as an annotation on another import, `import a.Gen` with `@Gen import b.T`, or JenkinsPipelineUnit's `import ...lib.Library` with `@Library('x@main') import ...` (also `@Gen import static ...`, `@a.Gen`, and names in the annotation's arguments). Removing it broke compilation. The fix checks now also refuse to remove an import whose name is still a name anywhere else in the file (outside strings, comments and other imports' names), whatever UnusedImport makes of it. Other places a name can be used (package annotations, annotation arguments, class literals, bounds, `throws`, `instanceof`, `as`, casts, `catch`, method references, `{@link}`, `"${X.y}"`) were checked and already counted. ([#165](https://github.com/costajohnt/groovyfmt/issues/165))
- `--lint --fix` finds the fixes that fail its checks by halving instead of trying each fix alone, so a large file whose fixes fail together no longer takes quadratic time: halves of the failing set are checked and only failing halves are split again, about 2 log2(n) checks per failing fix instead of one per fix. On a 113 KB Spock spec with 1,003 UnnecessaryGString fixes, a release build took 23.6 s to refuse it and now takes 0.5 s; with one fix that fails alone, 23.5 s before and 1.1 s now, same output. The checks are unchanged. Fixes that fail only together, each passing alone, still leave the file as it was. ([#160](https://github.com/costajohnt/groovyfmt/issues/160))
- A closure's or block's whole body on one line that declares a variable with no value, `{ Foo bar }`, `{ x -> java.util.List l }`, `if (c) { Foo bar }`, is read as the declaration Groovy reads, not as the command call `Foo(bar)`, which it had been since 0.19.0. As in Groovy 2.4, 3 and 4, it is a declaration when the type's last part starts with a capital letter; `{ foo bar }`, `{ Foo.bar baz }`, `{ _Foo bar }` and `{ this.Foo bar }` stay command calls. Formatting is unchanged; lint rules see the declaration (UnusedVariable reports an unused one). The grammar pin moves to tree-sitter-groovy 7006b4e. ([#147](https://github.com/costajohnt/groovyfmt/issues/147))

## 0.20.0 (2026-11-16)

### Added

- The Jenkins lint rules check the declarative pipelines of shared library steps: a `pipeline { }` in a top-level `call` method of a `.groovy` file directly in a `vars` directory, directly in the method's body (after any other statements) or in an `if` branch there, with reports at its lines in the file. Before, only a Jenkinsfile or a file whose first statement is `pipeline { }` was checked, which missed most declarative pipelines in shared libraries. Jenkinsfiles are checked as before. On 922 step files in field-trial clones of shared libraries, all 32 pipelines in them (in 28 files, 14 of them in `if` branches) are now checked, with no reports.
- `--lint --fix` fixes `Groovy24EmptyElement` by removing the extra comma (`foo(a,,b)` becomes `foo(a,b)`, the call Groovy 2.4 already compiled, now valid on Groovy 3 and 4; only a lone empty element without a trailing comma, the one form 2.4 accepts), and `UnnecessaryGString`, when turned on, by single-quoting the string (`"x"` becomes `'x'`, the same String constant; not a string with a `\u` escape). A report whose message quotes code a fix rewrites (`"a" == "b"`) no longer makes the fix fail its checks.

### Fixed

- The grammar pin moves to tree-sitter-groovy c32f931. Newly accepted, as Groovy reads them: a `final` declaration with a type and names without values, `final String a, b`, `final int c, d` ([#155](https://github.com/costajohnt/groovyfmt/issues/155)); `final String a` alone is now one typed declaration, where the type was read as the name and the name as a statement of its own. An annotated `final` declaration as the first statement of an `if`, `while` or `for` block, `@Nullable final x = g()`, which was read as a closure's parameter ([#156](https://github.com/costajohnt/groovyfmt/issues/156)). A dotted generic array type after `as` or `instanceof`, `as java.nio.file.WatchEvent.Kind<?>[]`, `instanceof Map.Entry<K, V>[]` ([#157](https://github.com/costajohnt/groovyfmt/issues/157)).
- UnusedVariable no longer reports a declaration whose value is returned: the last statement of a method that is not `void`, of a closure or of a lambda's block (`private Foo getFoo() { Foo foo = lookup() }`, `{ -> def x = 1 }`), where removing it as advised would change the return value. Only the last name, and only with a value, is skipped; in a `void` method, a constructor or a Spock feature or fixture method (`def "adds"()`, `def setup()`), whose value nothing reads, it is reported as before. ([#158](https://github.com/costajohnt/groovyfmt/issues/158))

## 0.19.0 (2026-11-15)

### Added

- Lint rule `Groovy24EmptyElement` (on by default): an empty argument, list element or map entry, `foo(a,,b)`, `[a, , b]`, `[a: 1,, b: 2]`, which Groovy 2.4 drops and Groovy 3 and later reject. It is reported at each extra comma. ([#105](https://github.com/costajohnt/groovyfmt/issues/105))
- Gradle lint rules from the build script's syntax alone ([#63](https://github.com/costajohnt/groovyfmt/issues/63)): `GradleSpaceAssignment` (on by default) reports Groovy DSL space assignment, `description 'x'` for `description = 'x'`, which Gradle 8.12 deprecated, for the project's `description`, `group` and `version` and a task's `description` and `group` when the statement stands alone (not in a call chain like `group 'a' version 'b'`), and is quiet under a wrapper older than 8.12. `GradleDependencyTuple` (off) reports a dependency in map notation that the string `'group:name:version'` says the same as (deprecated in Gradle 9.1), and `GradleDependencyParentheses` (off) a dependency in parentheses with no closure after it. All three are fixable. On 6,171 field-trial build scripts, fixed-seed samples of 40 reports per rule had no false positives.
- `--lint --fix` fixes Gradle reports with a mechanical replacement ([#64](https://github.com/costajohnt/groovyfmt/issues/64)): `testCompile`, `runtime` and `testRuntime` become `testImplementation`, `runtimeOnly` and `testRuntimeOnly`; a plain `jcenter()` becomes `mavenCentral()`, or goes when the block has `mavenCentral()`; `task name << { }` becomes `task name { doLast { } }`. `compile` is fixed only with `gradle_compile_replacement = "implementation"` (or `"api"`) in the config's `[lint]` table, since only the build's author knows which; its message says so. Fixes can now replace code as well as delete it, under the same checks. A rename is fixed only in a file that applies a Java plugin (`java`, `java-library`, `groovy`, `application`, Kotlin JVM, Ratpack, Android's `com.android.*` module plugins, ...), and `compile` becomes `api` only under `java-library` or `com.android.library`; otherwise the report says why. A fix that fails the checks is dropped and the file's other fixes are made, and fixing repeats until nothing is left to fix (up to 64 passes, was 6).

### Fixed

- Default mode keeps tab-aligned columns when it re-indents a line by other than a whole tab stop: a tab between two tokens on such a line becomes the spaces up to its tab stop of the line as written, the same tabs and spaces `normalize_spacing` expands. Running `normalize_spacing` on default-formatted output now gives what it gives on the original, instead of splitting a tab-aligned map into two columns or collapsing it. Lines with no tab after their indent, and lines whose indent moves by whole tab stops, are unchanged; tabs in strings and comments and before a trailing comment stay. ([#133](https://github.com/costajohnt/groovyfmt/issues/133))
- `--explain UnusedPrivateMethod` and `--explain UnusedPrivateField` cover a private member used only by a DSL script that runs with the class as its delegate (`DelegatingScript`, a builder), and recommend `@SuppressWarnings('UnusedPrivateMethod')` / `('UnusedPrivateField')` on the member or class. UnusedImport on an aliased import (`import a.B as C`) names the alias: `The alias [C] of the [a.B] import is never referenced`. ([#117](https://github.com/costajohnt/groovyfmt/issues/117))
- The grammar pin moves to tree-sitter-groovy 84f3ad2. Newly accepted, as Groovy reads them: a lambda whose body is a command call (`[1, 2].each(v -> println v)`, `def f = (x) -> println x`, Groovy 3 and 4, [#137](https://github.com/costajohnt/groovyfmt/issues/137)); Groovy 2.4's empty argument, list element and map entry (`foo(a,,b)`, `["off", "cool", , "heat"]`, `[a: 1,, b: 2]`), which formatting keeps as written: no space is added or removed between its commas or after the last one, and a line is never broken there ([#105](https://github.com/costajohnt/groovyfmt/issues/105)). Also from [#114](https://github.com/costajohnt/groovyfmt/issues/114): a multiple assignment as a `for` loop's init (`for (def (int i, int j) = [0, 0]; i < 5; i++)`), type-use annotations on a type-parameter bound (`<T extends @Deprecated CharSequence>`), named and spread-map indexes (`A[x: 1, y: 2]`, `A[*: m]`), several or named indexes after `?[` (`a?[1, 2]`, `A?[name: 1]`), and a triple-quoted string whose content ends with its quote character (`'''a='b''''`, `"""say "hi"""""`).
- The grammar pin moves to tree-sitter-groovy ba0dbb7. `pipeline {` is the Jenkins declarative block only when its closing `}` ends the statement; otherwise it is a call to a method named `pipeline` with a closure, so `pipeline { a = 1 } | 1`, `pipeline { }.with { }`, `?.` and `==` after it parse, and `pipeline { a } + 1` is one expression instead of two statements. Jenkinsfiles parse as before ([#143](https://github.com/costajohnt/groovyfmt/issues/143)). A closure or block whose whole body is a command call with one name argument is read as that call (`{ x -> println x }`, `{ println it }`), not as two statements ([#142](https://github.com/costajohnt/groovyfmt/issues/142)). Also from [#114](https://github.com/costajohnt/groovyfmt/issues/114): a spaced call with a lambda argument, `configurations.all (Configuration it) -> {`, `def r = foo () -> {` (Groovy 3 and 4).
- A block opened on the line where a multi-line string ends (`foo(x: '''` ... `''') {`, common in `podTemplate(yaml: '''...''') { }`) is indented from the statement around it, not from that line's column 0. Both modes; layout only. ([#144](https://github.com/costajohnt/groovyfmt/issues/144))
- GradleRemovedApi no longer reports `configurations.testRuntime` (or another removed configuration) when the file makes a configuration of that name: listing it in a `configurations { }` block, or reading it there, as `integrationTestRuntime.extendsFrom testRuntime` does. ([#145](https://github.com/costajohnt/groovyfmt/issues/145))

## 0.18.0 (2026-11-15)

### Added

- A directory walk takes a file with no extension whose first line is a `#!` that runs groovy (`#!groovy`, `#!/usr/bin/groovy`, `#!/usr/bin/env groovy`, with or without arguments). Only the first 256 bytes of an extensionless file are read for this, and files with other extensions or ending in `~` aren't opened. Named on the command line, a file is taken by the same shebang check, which now looks at the interpreter rather than for `groovy` anywhere in the line. Such a script is Groovy, not a pipeline: the Jenkinsfile lint rules check it only when `pipeline { }` is its first statement. ([#116](https://github.com/costajohnt/groovyfmt/issues/116))

### Fixed

- Pipelines named `<name>-Jenkinsfile`, `<name>_Jenkinsfile` (`jenkins/rstan-Jenkinsfile`, [#134](https://github.com/costajohnt/groovyfmt/issues/134)) and `*.jenkins` (any case, [#116](https://github.com/costajohnt/groovyfmt/issues/116)) are Jenkinsfiles, like `Jenkinsfile_*`: taken when named on the command line, found by a directory walk when they parse as Groovy, and checked by the Jenkinsfile lint rules. The pre-commit hooks, the VS Code extension and the JetBrains plugin cover them.
- The grammar pin moves to tree-sitter-groovy 7be76f7. Newly accepted, as Groovy reads them: a comparison or other expression as a Groovy 4 switch arrow case label (`case a < b -> 3`, `case c > d -> 4`); the name before `->` was read as a lambda's parameter ([#131](https://github.com/costajohnt/groovyfmt/issues/131)). `case FOO ->`, `case String ->`, `case List<String> ->`, `case 1 ->` and `case APRIL, MAY ->` are as before. A Hubitat `#include namespace.Library` line at column 0 is read as a comment and kept as written, so drivers and apps that use Hubitat libraries are formatted and linted instead of skipped ([#115](https://github.com/costajohnt/groovyfmt/issues/115)). Also from [#114](https://github.com/costajohnt/groovyfmt/issues/114): several `#!` lines opening a script (nix-shell style).

## 0.17.0 (2026-11-15)

### Fixed

- With `normalize_spacing`, a map or argument list whose first entry is on the line of its `[` or `(` is no longer left half aligned when re-indenting moves the later keys out of the first key's column: no key in it keeps padding before its `:` then (`foo([projectId: 1,` over `    description: 3])`). When the first key still lines up, the keys stay aligned. ([#123](https://github.com/costajohnt/groovyfmt/issues/123))
- The grammar pin moves to tree-sitter-groovy 7734e05. Newly accepted, as Groovy reads them: a generic type as a switch case label (`case List<String>:`, `case Map<String, Integer>:` in Groovy 3 and 4, `case List<String> -> 1` in Groovy 4, [#126](https://github.com/costajohnt/groovyfmt/issues/126)); `final (a, b) = [1, 2]`, also after a Spock label (Groovy 3 and 4, [#127](https://github.com/costajohnt/groovyfmt/issues/127)); record component defaults (`record R(boolean a, boolean b = false) {}`, Groovy 4, [#128](https://github.com/costajohnt/groovyfmt/issues/128)); and a string-headed command call with several arguments (`"foo" p, 2`, `"${op}" p, 2`, [#129](https://github.com/costajohnt/groovyfmt/issues/129)). Also from [#114](https://github.com/costajohnt/groovyfmt/issues/114): a script method whose only modifier is an annotation (`@CompileStatic foo(Integer id = 0) {}`) and closure varargs with a default or after `def` (`{ long... z = 123 -> z }`, `{ @A final def String... z -> z }`). On the 23,794-file corpus nothing changes (85 skipped, same output).
- The grammar pin moves to tree-sitter-groovy 58db493. A method with annotations, modifiers and a return type after another member and a comment (`def x = 1`, `// doc`, `@Deprecated private boolean isLeaf() { }`) parses as a method, in a class and in a script. It was read as a field named after its return type and a constructor, so UnusedPrivateField reported `boolean` and UnusedPrivateMethod never saw the method. `@Field static final int N = 1` after a comment in a script is one typed declaration, not `int` and then `N = 1`. ([#122](https://github.com/costajohnt/groovyfmt/issues/122)) On the 23,794-file corpus nothing changes (85 skipped, same output).

## 0.16.1 (2026-11-15)

### Fixed

- The grammar pin moves to tree-sitter-groovy 0c4a05f. Newly accepted, as Groovy reads them: an `else` after an `if` whose body is a command chain (`if (a) or (b) or (c) {` then `} else {`, `if (a) foo b bar c` then `else {}`, [#109](https://github.com/costajohnt/groovyfmt/issues/109)); an annotation after `def` (`def @Shared String x` in a class, `def @Deprecated x = 1` in a method, [#110](https://github.com/costajohnt/groovyfmt/issues/110)); a classic `for` declaration without a value (`for (int i; i < 3; i++)`, [#111](https://github.com/costajohnt/groovyfmt/issues/111)); `default` and `case` as named-argument keys after another argument of a call without parentheses (`input name: "x", default: false`, [#112](https://github.com/costajohnt/groovyfmt/issues/112)); and Groovy 4 switch arrow cases with a name, type or several labels (`case FOO -> 1`, `case String -> {}`, `case APRIL, MAY -> ...`, `default -> 2`, [#113](https://github.com/costajohnt/groovyfmt/issues/113)). Also from [#114](https://github.com/costajohnt/groovyfmt/issues/114): a Groovy 4 colon case with several labels (`case 6, 9: yield "a"`), a `for` with an empty `;` body, an annotated for-in variable (`for (@Deprecated String s in l)`) and an annotated `def (a, b) = ...`. The one-line `case 1: foo default: bar`, which Groovy reads as `foo(default: bar)`, now parses that way too. On the 23,794-file corpus nothing changes (85 skipped, same output).

## 0.16.0 (2026-11-15)

### Fixed

- A directory walk no longer skips `build` directories in a repository with a `.git` but no Gradle or Maven build file, such as a Jenkins job repository's `jobs/build/x/Jenkinsfile`. A `build` directory is output only when its project (the nearest directory above it with a `build.gradle(.kts)`, `settings.gradle(.kts)`, `pom.xml` or `.git`) has one of those build files and no `src` directory lies between them, so Gradle's output, a subproject's included, stays skipped. `-v` now reports each directory a walk skips and why (`skipped dir jobs/build: build output`, `skipped dir .git: hidden`). (#98)
- The grammar pin moves to tree-sitter-groovy f24c54c. Newly accepted, as Groovy reads them: declarations and loops in a GString `${ }` body (`"${ def v = 1; v }"`, `"${ for (i in x) {} }"`, `while`, `try`, and `do` in Groovy 3 and 4; the body is left as written, [#99](https://github.com/costajohnt/groovyfmt/issues/99)); an annotation after a modifier (`static @Field x = 1`, `private static @Field String y`, `final @Deprecated x = 1` in a method, `static @Deprecated f() {}` in a class, [#100](https://github.com/costajohnt/groovyfmt/issues/100)); a comment on the line after a `\` line continuation, which stays where it is ([#101](https://github.com/costajohnt/groovyfmt/issues/101)); comma-separated initializers and updates in a classic `for` (`for (i = 0, j = 0; i < n; i++, j++)`, Groovy 3 and 4, [#102](https://github.com/costajohnt/groovyfmt/issues/102)); `in` as a variable name in a typed declaration and an assignment that starts a line (`InputStream in = null`, `in = f()`, Groovy 3 and 4; `a in b`, `!in` and `for (x in y)` are as before, [#103](https://github.com/costajohnt/groovyfmt/issues/103)); and an empty subscript on a string (`"x"[]`, `command "x" []`, [#104](https://github.com/costajohnt/groovyfmt/issues/104)). On the 23,794-file corpus nothing changes (85 skipped, same output).
- EmptyForStatement looks at every update of a classic `for`, so `for (; i < n; i++, it.next()) {}` walks an iterator and isn't flagged.

## 0.15.2 (2026-11-14)

0.15.1 was tagged but never published: a JetBrains plugin test raced LSP4IJ and failed the release build. 0.15.2 is the same code with that test fixed.

### Fixed

- Pipelines named `Jenkinsfile_*` and `Jenkinsfile-*` (`Jenkinsfile_k8s`, `Jenkinsfile-release`) are Jenkinsfiles, like `Jenkinsfile.*`: taken when named on the command line, found by a directory walk when they parse as Groovy (one ending in `~` or with a suffix such as `.md` or `.bak` isn't read), and checked by the Jenkinsfile lint rules. The pre-commit hooks take them when the rest of the name has no dot or `~`, and the VS Code extension and JetBrains plugin cover them. (#91)
- The grammar pin moves to tree-sitter-groovy 3f33f0f. A command call's one name argument may continue on a later line that starts with `.`, `?.` or `*.`, as Groovy 2.4, 3 and 4 read it: `tasks.x.mustRunAfter tasks` then `.y` is `tasks.x.mustRunAfter(tasks.y)`, where the file used to be skipped ([#90](https://github.com/costajohnt/groovyfmt/issues/90)). The unqualified `foo bar` then `.baz`, which parsed as two statements, is the same command call now. A name argument that ends its statement stays one, so `a.b key` then `-1` or `++i` are still two statements. On the 23,793-file corpus nothing changes (85 skipped, same output).

## 0.15.0 (2026-11-14)

### Fixed

- A directory walk no longer skips a package named `build` inside a `src` directory (`src/main/groovy/org/acme/build/X.groovy`, `buildSrc/src/main/groovy/.../build`). A `build` directory counts as a package only when a `src` directory lies between it and its project, the nearest directory above it with a `build.gradle(.kts)`, `settings.gradle(.kts)`, `pom.xml` or `.git`; so Gradle's output stays skipped, a subproject's included without a build file of its own too, and a checkout kept under `~/src` doesn't count. (#83)
- A directory walk finds pipelines named `*.Jenkinsfile`, `*.jenkinsfile` and `Jenkinsfile.*`, as the editor plugins do. A `Jenkinsfile.*` other than `Jenkinsfile.groovy` is taken only if it parses as Groovy, and one whose suffix marks docs, data, a template, a patch or a backup (`Jenkinsfile.md`, `.j2`, `.patch`, `.bak`, a trailing `~`) isn't read at all, so a walk never fails on or rewrites a `Jenkinsfile.tpl`. The pre-commit hooks take `*.jenkinsfile` too. The Jenkinsfile lint rules apply to `*.Jenkinsfile` too. (#84)
- `normalize_spacing` treats a tab between two tokens as spaces to the next tab stop (every 8 columns, or `indent` with `use_tabs`), as an editor shows it: `foo(a,\tb)`, `if (x)\t{ }` and `def a =\t1` get their one space, as runs of spaces did. Tabs in indentation, strings, comments, Spock tables and gaps left as written stay. (#85)
- EmptyForStatement no longer flags a for-in loop over anything but a literal (`for (d in data) {}` may be draining an iterator), or a `for (;;)` loop whose update calls or reads a field (`for (n = head; n.next != null; n = n.next) {}`), matching the `while` exemption. An empty loop over a literal list, map, range or string, and one that only counts (`for (int i = 0; i < n; i += 1) {}`), are still flagged. (#86)
- The grammar pin moves to tree-sitter-groovy fa12ca5. Newly accepted: spaces inside a parameter type's type arguments (`def f(Map < String, String > m) {}`, also in constructors and nested, [#79](https://github.com/costajohnt/groovyfmt/issues/79)); `yield` as a name outside a yield statement (`{ a, yield -> yield.call(a) }`, `{ yield -> yield(1) }`, [#80](https://github.com/costajohnt/groovyfmt/issues/80)); `var` as a command call's name with named arguments (`var message : "Hi there"`, [#81](https://github.com/costajohnt/groovyfmt/issues/81)); and an unspaced ternary whose first branch is a list or map (`n.a()?[x: 1]:[x: 2]`), read as Groovy 2.4 and 3 read it, which Groovy 4 rejects ([#82](https://github.com/costajohnt/groovyfmt/issues/82)). `a?[i]` stays a safe index everywhere else, including before the `:` of an enclosing ternary, `case` or `assert`. On the 23,766-file corpus nothing changes (85 skipped, same output).

### Security

- The GitHub Action checks a download from an immutable release (v0.14.0 and later) against GitHub's release attestation with `gh release verify-asset`, so a replaced archive and `.sha256` no longer pass. It still compares the `.sha256` for every release, the older mutable ones included. The check needs gh 2.81.0 or later on the runner; with an older gh an immutable release fails to install rather than install unverified.

## 0.14.1 (2026-11-13)

### Fixed

- The release workflow attaches the JetBrains plugin zip when it creates the GitHub release. Releases are now immutable, so the zip can't be added after publishing, and v0.14.0's release went out without it.

## 0.14.0 (2026-11-13)

### Added

- A JetBrains IDE plugin in `editors/jetbrains` for IntelliJ IDEA, Android Studio and the other IDEs based on IntelliJ Platform 2024.2 or later, Community Edition included. It starts `groovyfmt --lsp` through Red Hat's LSP4IJ client for `*.groovy`, `*.gvy`, `*.gy`, `*.gsh`, `*.gradle`, `*.jenkinsfile`, `Jenkinsfile` and `Jenkinsfile.*`: parse errors and lint violations as you type, quick fixes and fix all, and **Code | Reformat with groovyfmt**. Reformat Code keeps the IDE's own Groovy formatter unless the setting "Use groovyfmt for Reformat Code" is on. It finds groovyfmt as the VS Code extension does (a project path setting and `node_modules` only in a trusted project, an IDE-wide absolute path, `PATH`) and otherwise offers to download the matching release, checked against SHA-256 checksums packaged into the plugin when the release is built. Each release attaches `groovyfmt-jetbrains-<version>.zip`; publishing to JetBrains Marketplace is set up but off until the repository variable `PUBLISH_JETBRAINS` is set.
- [Editors](docs/editors.md) describes running groovyfmt as an LSP4IJ user-defined language server, with no groovyfmt plugin.

## 0.13.1 (2026-11-13)

### Changed

- The VS Code extension's identifier is `groovyfmt.groovyfmt` (publisher `groovyfmt`). It was `costajohnt.groovyfmt` in the 0.13.0 release download, which was never on a marketplace. Update `editor.defaultFormatter` if you set it by hand.

## 0.13.0 (2026-11-13)

### Added

- `groovyfmt --import-codenarc <FILE>...` prints the `[lint]` table of a `.groovyfmt.toml` that carries over a CodeNarc configuration: ruleset XML, a Groovy ruleset, `codenarc.properties`, or npm-groovy-lint's `.groovylintrc.json`. Each groovyfmt rule named after a CodeNarc rule comes out on or off as the configuration says, and the rules it can't carry over follow as comments: those groovyfmt has no equivalent for yet, those that need type information, the formatting rules the formatter covers (with the settings that cover them), the properties it ignores, and anything it couldn't interpret. Nothing in a configuration is run and nothing is fetched. The rulesets CodeNarc bundles and npm-groovy-lint's presets come from tables generated from CodeNarc 4.0.0 and npm-groovy-lint 19.0.1 (`scripts/codenarc-data.py`), and other referenced rulesets are read only from inside the configuration's directory. `-v` shows where each rule's setting comes from. On the 37 CodeNarc configurations in about 120 open source projects it reads all of them. ([migrating from CodeNarc](docs/lint.md#migrating-from-codenarc))
- Ten lint rules from CodeNarc's `basic`, `unnecessary` and `naming` rulesets, the ones most often enabled in those 37 configurations that a single file's syntax decides: `UnnecessaryInstanceOfCheck` (`!x instanceof T`), on by default, since all 15 places it reports in those projects are bugs; and, off by default, `BigDecimalInstantiation`, `BitwiseOperatorInConditional`, `ClassNameSameAsFilename`, `DoubleNegative`, `EmptySynchronizedStatement`, `ForLoopShouldBeWhileLoop`, `IntegerGetInteger`, `RandomDoubleCoercedToZero` and `UnnecessaryModOne`, which on the same code report mostly what is written that way on purpose (bit-flag tests, `!!x` to make a boolean, deliberate system property reads, `x % 1` on decimals), report nothing, or check a convention.

- A VS Code extension in `editors/vscode` that starts `groovyfmt --lsp` with no setup: formatting of documents and selections (and on save, through VS Code's settings), parse errors and lint violations as you type, quick fixes and fix all (`source.fixAll.groovyfmt`) for `*.groovy`, `*.gvy`, `*.gy`, `*.gsh`, `*.gradle`, `*.jenkinsfile`, `Jenkinsfile` and `Jenkinsfile.*`. It runs `groovyfmt.path`, the workspace's npm package or `groovyfmt` on `PATH`, and otherwise offers to download the matching release, checked against the SHA-256 checksums packaged into the extension when the release was built. An untrusted workspace can't choose the binary. Each release attaches the `.vsix`; publishing to the VS Code Marketplace and Open VSX is set up but off until the repository variables `PUBLISH_VSCODE` and `PUBLISH_OPENVSX` are set.

### Changed

- `max_line_length` wraps long class, interface, trait, enum and record headers, before `extends`, `implements` or `permits` (as few of them as leave the first line fitting) and, when a clause is still too long on its own line, after each comma between its types. The `{` stays at the end of the last line. Groovy's grammar takes a newline at each of these places. On about 62,000 Groovy files from open source projects at `max_line_length = 120`, header lines over the limit drop from 1,339 to 107. What is left is headers inside strings, a single type too long for a line of its own, and long type parameters, which are never broken.
- `docs/releasing.md` describes what the GitHub Action verifies about a download today and how to harden it with immutable releases.

## 0.12.0 (2026-11-13)

### Added

- Seven Jenkinsfile lint rules for what the Declarative Pipeline plugin's parser and validator reject when a build starts, on by default: `JenkinsParallelNesting` (a `parallel` or `matrix` inside another, or `agent` or `tools` on the stage holding one), `JenkinsWhenNesting` (`allOf`, `anyOf` and `not` with the wrong number of conditions or with arguments, and nested conditions under any other condition), `JenkinsMatrixAxes` (a matrix without `axes`, an axis without a valid `name` or `values`, repeated axis names or values, empty `excludes`), `JenkinsInputSection` (a stage `input` without `message`, an unknown or repeated field), `JenkinsEnvironmentEntry` (an `environment` line that isn't `KEY = value`, an invalid or repeated key, a value such as `params.X` that must be quoted), `JenkinsDuplicateOption` (an option or trigger twice) and `JenkinsToolVersion` (a `tools` line without exactly one installation). On the plugin's own test pipelines the Jenkins rules now catch 81 of the 132 invalid ones (49 before); the other 51 need the installed plugins or a running Jenkins to judge. Of its 289 other test pipelines, they report only 6, all of them pipelines its tests expect to fail or tests marked `@Ignore`. They report nothing on the other real pipelines in about 120 open source repositories.
- `GradleRemovedApi`, on by default, for what the Gradle upgrade guides list as removed: the `maven` plugin and `uploadArchives` (7.0), the `findbugs`, `jdepend`, `osgi` and announce plugins (6.0), `configurations.compile` and the other removed configurations (7.0), and an archive task's `archiveName`, `baseName`, `classifier`, `destinationDir`, `appendix` and `extension` (8.0). The message names the version and the replacement. Like `GradleRemovedConfiguration`, it stays quiet when the nearest Gradle wrapper pins a version that still has the construct. In about 120 open source repositories it reports 9 places, all of them builds whose own wrapper no longer has what they use.

### Fixed

- EqualsOverloaded no longer reports a typed `equals(T)` when the class, or a superclass declared in the same file, also declares `equals(Object)`, which can delegate to it, and no longer reports an abstract (bodyless) `equals` declaration. A superclass in another file can't be seen, so a subclass's `equals(T)` there is still reported.
- EqualsAndHashCode no longer reports an abstract class whose `equals(Object)` calls one of its abstract methods (equality, and so `hashCode`, is left to the subclasses), or an `equals(Object)` that is never broader than identity (its body is just `false`, or `this.is(o)` and `o == null` tests joined by `||`), which the inherited `hashCode()` already satisfies.
- EmptyWhileStatement and EmptyForStatement no longer report a loop whose condition does the work with a call, an assignment or an increment, as in `while (in.read() != -1) {}`. `while (true) {}` and `for (x in xs) {}` are still reported.
- The DeadCode documentation no longer reads as if a `break` after a `break` were exempt: only a `break` after a `return` or `throw` (the switch-case habit) is, and a doubled `break` is still reported.

## 0.11.0 (2026-11-13)

### Changed

- `max_line_length` wraps more of the long lines it can. New break points, each where Groovy's grammar reads the code the same with or without the line break:
  - a method's or constructor's parameter list with two or more parameters, one parameter per line (inside `(…)`, where Groovy's lexer drops newlines)
  - an annotation's arguments, and a list in them, when nothing follows the annotation on its line (also inside `(…)` and `[…]`)
  - a call's only argument, or a list's only item, after the opening bracket and before the closing one, when the argument is at least half as wide as what comes before it and then fits on its line (or is an operator expression or a chain that breaks further), only closing brackets, `,` or `;` follow it, and an `=` before it can't break instead; what is inside it then breaks if it must. A list, map or closure as the only argument, or a call ending in arguments that break that way (`f(g(a, b))`, `f(g(h([a, b])))`), breaks inside itself
  - after each comma of a parenthesis-free command call's arguments (`implementation group: 'a',` then `name: 'b'`), when nothing but a comment follows the call on its line and the line up to the first comma then fits (`argumentList : firstArgumentListElement (COMMA nls argumentListElement)*`)

  With `max_line_length = 120`, of the lines over the limit that a break could shorten (leaving out lines inside multi-line strings and comments, lines long only because of a trailing comment, and lines holding a string too long to fit anyway), wrapping now shortens 62% in the corpus (was 46%) and 68% in the trial repositories (was 50%). For every new kind of break, generated cases and a sample of 300 wrapped corpus files parse to the same AST with Groovy 4 before and after wrapping. Without `max_line_length`, output is unchanged.
- Wrapping is faster: it no longer parses the formatted text again before its first pass, or the wrapped text again after its last, since both were already parsed (the same checks run on those parses). On the corpus with `max_line_length = 120`, formatting took 2.4 to 2.5 times the CPU time it takes without wrapping (two measurements, each the mean of two runs); that is now 1.9 to 2.0 times for the same output, and 2.1 to 2.2 times with the new break points above, which wrap more.

## 0.10.0 (2026-11-12)

### Fixed

- A file named on the command line was formatted as Groovy whatever its name, so `groovyfmt *` or `groovyfmt $(git ls-files)` rewrote a Makefile (its recipe tab removed) or a YAML file (its indentation flattened) and exited 0. A named file is now formatted, checked or linted only when a directory search would find it (`*.groovy`, `*.gradle`, `*.gvy`, `*.gy`, `*.gsh`, `Jenkinsfile`), when it is a pipeline named `Jenkinsfile.*` or `*.jenkinsfile`, or when its first line is a `#!` that runs groovy. Any other named file is skipped as `not a Groovy file` (listed under `-v`, failing `--strict`, `"status":"skipped"` in JSON). The new `--force` option reads every named file as Groovy, as before. `--stdin`, `--stdin-filepath` and `--lsp` are unchanged.
- On Linux and macOS, a file rewritten in place between groovyfmt's read and its write (an editor or a file watcher saving it, same inode) was overwritten with the formatted old text. The check before the write compared only the device and inode; it now also compares the size, the modification time and the contents read again, as on Windows, so the newer text stays and the file is reported as `file changed while formatting` (exit 2).
- `--lint` (and `--lsp`) could die of a stack overflow, losing the results for every file in the run, on a Spock `where:` row of tens of thousands of cells or a Jenkinsfile with thousands of nested blocks (`dir { dir { ... } }`, stages in stages, `allOf` in `allOf`). Data table cells are now counted without recursion, and Jenkins blocks nested more than 64 deep are not checked. Lint output on the corpus is unchanged.
- `GradleRemovedConfiguration` reported `compile`, `runtime`, `testCompile` and `testRuntime` in builds pinned to a Gradle that still has them. They were removed in Gradle 7.0, so a script whose nearest `gradle/wrapper/gradle-wrapper.properties` (in its directory or above) has a `distributionUrl` below 7.0 is no longer reported. Across about 90 open source repositories this drops 1,766 of 3,746 reports (all in builds on Gradle 2 to 6); the 1,980 left are under wrappers at 7.0 or later.
- `UnusedImport` reported, and `--lint --fix` deleted, a static import of a getter or setter that the file uses as a property (`import static a.Utils.getAppEnvironment` with `"$appEnvironment"`), which Groovy resolves through that import; removing it broke the build. Such an import now counts as used where the property name appears (40 reports in the trial repositories).
- `UnusedPrivateMethod` and `UnusedPrivateField` reported members that another file uses, which Groovy allows because it doesn't enforce `private`: `it.generateMethods()`, `postProcessingService.getLayerSampleInfo()`, a `@Mixin` class's method called bare, `Constants.DEFAULT_PORT`, a fixture field a spec checks by name. Before reporting, the rules now search the project's other Groovy files for the name (after `.`, `?.`, `.&`, `.@` or `::`, as a whole string, or for a method called bare) in a file that names the member's class and doesn't declare a class of that name itself. The project is the nearest directory with `.git` or a config file, found the same way however groovyfmt is run (`--lint .`, named files, `--changed-since`, the LSP), walked as a directory walk is (exclude patterns honored, no symlinks), and read only when a file has a report of these rules. Past 20,000 files, 256 MiB, or a file over 10 MiB, the two rules report nothing in that project. In the trial repositories this drops 25 of 219 `UnusedPrivateMethod` and 12 of 152 `UnusedPrivateField` reports; in a sample of 19 of them, 18 were used elsewhere and 1 was a same-named class in another package. No other report changes.
- `UnusedVariable` no longer reports Spock's `IOException e = thrown()`, where the declared type is the exception expected and removing the variable changes the test (50 reports), or a variable named `ignore` or `ignored`, which is unused on purpose (3 reports).
- The GitHub Action, with no `version` input, failed with only `release not found` when the version in its ref's `Cargo.toml` has no release (`@v0.9.0`, whose release run failed, or `@main` after a version bump and before its release). It still fails there rather than install a release the ref didn't name, but the error now names the missing release and says to use a release tag or `version: latest`. The README no longer says `main` installs the latest release, and the CI `action` job now runs the action from a ref at the latest release and from one with no release. The Gradle plugin's message for a missing release (HTTP 404) no longer says the repository is private; it says the release may not exist and how to pick one.

### Changed

- The README is now a short front page: what groovyfmt is, why it is safe to run, install, quick start, and a few lines per topic. The reference material moved, unchanged in substance, to `docs/`: `usage.md` (command line), `formatting.md`, `configuration.md`, `lint.md`, `output-formats.md`, `ci.md`, `editors.md`, `agents.md`, `windows.md` and `coverage.md`. The README now lists `cargo install groovyfmt` (0.9.2 is on crates.io), drops the stale private-repository note for pre-commit, updates the pipeline-library lint example to today's output, and dates the npm-groovy-lint benchmark to the build that had 14 rules on by default (today 46 are). `--help` points at `docs/output-formats.md` for the JSON schema.

## 0.9.2 (2026-11-12)

### Fixed

- `normalize_spacing` could leave a file that a second run changed again. A line whose respacing would have moved an aligned `=`, `:` or comment was held as written, judged against how its neighbors were written, and stayed held after those neighbors changed and the reason was gone; a second run, starting from the new text, respaced it. Found on a Grails `application.groovy` (streamaserver/streama). Every decision to keep spacing is now made from the current text of the line and its neighbors and checked again on each pass, so the output is a fixed point by construction. A new test edits formatted output (a space deleted, a space added before `:` or `=`, a trailing `;` removed, a line deleted) and requires one more run to settle; over the corpus and the trial repositories (48,033 files), with `normalize_spacing`, with `max_line_length = 120`, with both, and after `--lint --fix` at every combination of the two, no file fails it (0.9.1: 1 file in each set with `normalize_spacing`).
- A file whose write failed (read-only, held open by another program on Windows, a directory that can't be written, a file changed while formatting) was still counted in `reformatted N of M files`. It is now only an error: exit 2, `"status":"error"` with the reason in JSON, and not counted as reformatted or fixed.
- The test suite's timing checks measured on fast machines against a 50 ms floor, under which a quadratic slowdown could pass. They now grow the input (or, at a hard input limit, repeat the call) until a run costs 100 ms, and the wrapping test that compared elapsed time with 60 s uses the same check. No change to groovyfmt's behavior.

### Changed

- With `normalize_spacing`, a single space before the `:` of a map key or named argument stays only when a nearby line has the `:` of a key of a different length in the same column (`9 :` over `10:`). Keys of the same length that happen to line up (`access :` over `access :`) now lose the space, so rows of one map no longer come out half with `access :` and half with `access:`.
- With `normalize_spacing`, a run of spaces before a trailing comment absorbs a change earlier on its line only when the comment lines up with something on a nearby line that stays where it is. When the lines around it change the same way, the comment now moves with them and stays in their column, instead of staying put while theirs move.
- Together, on the 23,766-file corpus with `normalize_spacing` on: `unchanged=13068 formatted=10613 lines_changed=602095` (0.9.1: 602,094); over the corpus and the trial repositories (48,046 files), 577 lines in 146 files come out differently from 0.9.1. With the option off, output is unchanged.

- The grammar pin moves to tree-sitter-groovy 9129e32. Newly accepted: several divisions inside GString interpolations on one line (`"${a/1000f},${b/1000f}"`); a slashy string starting with `=` (`split(/=/, 2)`); an empty map as an index (`render [:] as JSON`, which Groovy reads as `render[:]`); command calls on a safe-navigation or spread-dot receiver with a positional first argument or as a value (`resolver?.setLocale request, response, l`, `def saved = [a, b]*.save flush: true`), with a ternary first argument (`menuIcon ext == 'pdf' ? A : B, m`), and on a dotted receiver as a call's first argument (`form(new Spec().ui new Attachment(), { })`, where the command takes the rest of the arguments); `final` before a parameter annotation; and files with classic Mac line endings (a lone CR), whose line comments now end at the CR and which keep their CR line endings when formatted. A `/` right after an operand on its line is now always division, as in Groovy, so `x = a/2 + b/2` no longer reads `/2 + b/` as a slashy string. On the 23,766-file corpus nothing changes (85 skipped, same output); across five trial directories of 38,413 files, skipped files go from 265 to 253 and no file that parsed before fails now.

## 0.9.1 (2026-11-10)

The first published release of the 0.9 line: 0.9.0 was tagged but its release run failed on macOS, so no 0.9.0 binaries exist. Everything listed under 0.9.0 below is in this release.

### Fixed

- A self-test of the test suite's own timing helper failed on fast machines (the macOS runners), which stopped the 0.9.0 release. No change to groovyfmt's behavior.

## 0.9.0 (2026-11-10)

### Added

- `max_line_length` config option (40 to 400, no default): wrap lines longer than that many columns where a line break is safe in Groovy. It only adds line breaks: an argument list, list literal or map literal with two or more items breaks one item per line (inside brackets, where Groovy's lexer drops newlines), a chain of three or more calls breaks before each `.` but the first, a binary expression after each `||`, `&&`, `==`, `!=`, `+` or `-` of its lowest-precedence level, a ternary after `?` and `:`, `?:` after itself, and as a last resort an assignment after `=`. Operators always end the line. It never breaks inside a parenthesis-free command call, a closure or block written on one line, an annotation, an `import`, a `case` label, a Spock `where:` block or a string, and never joins lines. Each pass must parse to the same tree as the input, and the result must keep every token and the tree shape, or the file is formatted without wrapping. With `max_line_length = 120`, over the 23,766-file corpus and the files of 81 trial repository directories (46,014 files in all), it wraps 8,715 files and brings the lines over 120 columns from 89,754 to 58,989; the rest are mostly lines inside strings and comments, strings too long to fit, trailing comments, and lines with no break this allows. Formatting twice changes nothing, no file is newly skipped and none falls back to formatting without wrapping, at 100 and 120 columns with and without `normalize_spacing`. On a sample of 3,000 wrapped files, Groovy 4.0.33's own parser accepts the wrapped text whenever it accepts the original, with the same parse tree and the same AST. `-v` lists files formatted without wrapping and why, and `--suggest-style` ignores the key. Without the key, output is unchanged.
- Windows x86_64: each release gets `groovyfmt-<tag>-x86_64-pc-windows-gnu.zip`, a single `groovyfmt.exe` that needs only Windows' own DLLs, with its `.sha256`. It is cross-compiled on Linux with mingw-w64 and tested on Windows Server 2022 (the whole test suite, NTFS write behavior, shells, a corpus sample) and under Wine (the whole test suite and corpus). Output matches Linux and macOS byte for byte: paths print with `/` in every format and patch, and line endings are never translated. Formatting in place stays a rename of a temporary file; what differs there (hard links, file permissions, how a changed file is detected) is in the README's Windows section. The GitHub Action, the npm packages (`@groovyfmt/win32-x64`) and the Gradle plugin install it on Windows x64. `scripts/ci-local.sh` builds it and runs the tests under Wine when mingw-w64 and Wine are installed.
- `--lsp`: a Language Server Protocol server on stdin and stdout for editors and coding agents. It formats documents and selections (as `--stdin --stdin-filepath` and `--lines` would, `normalize_spacing` included), publishes parse errors and lint violations (as `--syntax` and `--lint`), and offers the `--lint --fix` fixes as code actions (`source.fixAll.groovyfmt` and a quick fix per violation). Each document uses the config for its path, read again on every request, and `exclude` applies. Positions are UTF-16, or UTF-8 when the client offers it. Setup for Neovim, VS Code, Helix and Zed is in the README.
- pre-commit hooks in the repository (`repo: https://github.com/costajohnt/groovyfmt`): `groovyfmt`, `groovyfmt-check` and `groovyfmt-lint` run the binary on `PATH`, and `groovyfmt-source`, `groovyfmt-check-source` and `groovyfmt-lint-source` build it from source with cargo.
- A GitHub Action (`uses: costajohnt/groovyfmt@<ref>`): installs the release binary for the runner (Linux or macOS, x64 or arm64) after checking its `.sha256`, puts it on `PATH`, and runs it with `args` (default `--check --output-format github`).
- Packaging for npm (`npm/`, the `groovyfmt` package with one `@groovyfmt/<os>-<arch>` package per platform), Homebrew (`packaging/homebrew/`, a formula rendered from a release's checksums) and a Docker image (`Dockerfile`, `scratch` plus the static binary). None of these is published yet: the release workflow's `publish-npm` and `publish-image` jobs stay off until the repository variables `PUBLISH_NPM` and `PUBLISH_IMAGE` are set (`docs/releasing.md`). CI builds and runs each against the latest release.
- `--strict`: with `--check`, `--lint` or when formatting in place, list the files that were skipped (they don't parse, aren't UTF-8, are over 10 MB or nest too deeply) and exit 1 if there are any. Without it a skipped file never affects the exit status, so CI can pass on files nothing checked.
- `--` ends the options: every argument after it is a path, even one starting with `-`.
- `--syntax` only parses, and reports each place groovyfmt could not parse as `path:line:col: could not parse: <message>` (up to 10 per file, then a count of the rest), exiting 1 if any file doesn't parse. The message names a bracket left open, or quotes the text the grammar stopped at and where it was. `-v` and `--strict` print the same lines under each file skipped for a parse error, and `--stdin` prints them after its error.
- `--output-format json` for `--check`, `--lint`, `--syntax` and formatting in place: one JSON document on stdout with each file's status, skip reason and diagnostics (with end positions) and a summary, in a versioned schema documented in the README. `--output-format sarif` for `--lint` and `--syntax`: a SARIF 2.1.0 log for GitHub code scanning. File names and quoted source are escaped so they can't act as terminal escapes or workflow commands.
- `--lint --fix` removes unused and duplicate import lines and unnecessary semicolons in place, then reports what remains (exit 1 if anything does). Each fix is checked as formatting is: the result must parse cleanly, keep every other token and the shape of the parse tree, and lint with no new violations, or the file is left untouched and listed as `not fixed`. Files that don't parse are never fixed; writes follow the same symlink, owner, hard-link and `exclude` rules as formatting.
- `--diff` with `--check` (and `--lint --fix`): print a unified diff of the changes instead of the file names, writing nothing, for `git apply` or `patch -p1`. A file whose name or diff would print a control character, `##[` or a line starting `::` gets a `# groovyfmt: ... diff not shown` line instead.
- `--lines <start>-<end>` (repeatable) for one file or `--stdin`: change only those lines; every other line stays byte for byte, and the result passes the same token check as formatting.
- `--changed-since <rev>`: limit a run to the files that differ from a git revision, plus untracked files, under the working directory.
- `--explain <Rule>`: a rule's description, why it matters, flagged code and a fixed version, whether `--lint --fix` fixes it, whether it is on for the current directory, and the config lines to turn it off or on. `--rules` is unchanged.
- README: "Using groovyfmt with coding agents", with a Claude Code PostToolUse hook that formats and lints each Groovy file Claude edits and reports problems back to it, and an `AGENTS.md` / `CLAUDE.md` snippet.
- A Gradle plugin (`gradle-plugin/`, id `io.github.costajohnt.groovyfmt`) with `groovyfmtCheck` and `groovyfmtLint`, which `check` runs, and `groovyfmtFormat`. It downloads the release binary into `~/.gradle/groovyfmt/`, checks its `.sha256` before unpacking it, and reuses it; `binary` runs a local one instead. Gradle 7.6+ on Java 11+, configuration cache compatible. Not published yet: use it with `includeBuild` from a checkout (README, Gradle). The release workflow's `publish-gradle-plugin` job stays off until the repository variable `PUBLISH_GRADLE_PLUGIN` is set (`docs/releasing.md`).
- `normalize_spacing` config option (off by default): also fix the spaces between tokens within a line, in a conventional Groovy and Java style (one space around binary operators and after commas, `if (`, `foo(x)`, `[a: 1]`, `{ x }`, no space inside parentheses and brackets). It never moves a line break and never touches strings or comments. Alignment is kept: a run of spaces stays when the next token lines up with one on a nearby line, a line whose changes would move an aligned `=`, `:` or comment out of its column is left as it is up to that column, and Spock `where:` blocks are left exactly as written, as is spacing that could change how Groovy reads the code (`a -b`, `foo (x).bar()`, `a [1]`). The output must parse to the same tree shape as the input, or the file is formatted without spacing changes. On the 23,766-file corpus it changes 35,666 more lines in 4,455 files than formatting without it; formatting twice changes nothing, and no file is skipped that isn't skipped without it. Lines over 1,000 bytes keep their spacing, and a file whose alignment passes don't settle is skipped. With the option off, output is unchanged.

- Lint rules for declarative Jenkinsfiles, Gradle build scripts and Spock specs, for the structural mistakes those tools otherwise report only when a build runs (README, Lint rules). Jenkins: `JenkinsMissingSection`, `JenkinsConflictingSections`, `JenkinsUnknownSection`, `JenkinsStatementOutsideSection`, `JenkinsScriptRequired`, `JenkinsUnknownWhenCondition`, `JenkinsMisplacedOption`, `JenkinsDuplicateStageName`, `JenkinsStageName` and `JenkinsAgentForm`, checked on a top-level `pipeline { }` in `Jenkinsfile`, `Jenkinsfile.*`, `*.jenkinsfile` or any file that starts with one. Gradle (`*.gradle`): `GradleRemovedConfiguration`, `GradleJcenter`, `GradleLeftShiftTask` and `GradleDynamicVersion` (off by default). Spock: `SpockBlockOrder`, `SpockDataTableColumns` and `SpockEmptyBlock` (off by default). On the pipeline-model-definition plugin's own test pipelines the Jenkins rules report nothing on the 283 valid ones and catch 49 of the 132 invalid ones (49 of the 55 whose error is the kind these rules look for; the rest are step parameter, environment value and matrix axis errors, which need the installed plugins to judge). They report no false positives on about 300 other real pipelines, and the Spock rules that are on by default report nothing on Spock's own specs.
- 25 more general lint rules, named after their CodeNarc equivalents and chosen by how often 30 real CodeNarc configurations enable them, kept to what the syntax tree decides without type information (README, Lint rules). On by default: `UnnecessaryGroovyImport`, `ImportFromSamePackage`, `DeadCode`, `EqualsAndHashCode`, `EqualsOverloaded`, `ObjectOverrideMisspelledMethodName`, `ReturnFromFinallyBlock`, `EmptySwitchStatement`, `EmptyStaticInitializer`, `EmptyInstanceInitializer`, `BrokenNullCheck`, `RemoveAllOnSelf`, `MissingNewInThrowStatement`, `ExceptionNotThrown`, `UnusedPrivateField`, `UnusedPrivateMethod` and `UnusedVariable`. Off by default, because on real code they found almost only things written that way on purpose: `ThrowExceptionFromFinallyBlock`, `AssertWithinFinallyBlock`, `ToStringReturnsNull`, `DuplicateSetValue`, `ConstantTernaryExpression`, `ConstantAssertExpression`, `ComparisonOfTwoConstants` and `BrokenOddnessCheck`. Each was checked against CodeNarc's own test cases for it and on the 23,766-file corpus and 78 trial repository directories; the README says where groovyfmt deliberately reports less than CodeNarc. On the corpus a default `--lint` goes from 3,767 to 4,893 reports.

- Suppressing lint reports from the source: `// groovyfmt-ignore [Rule, ...]` for its own line (after code) or the next line (alone), `// groovyfmt-ignore-start [Rule, ...]` to `// groovyfmt-ignore-end`, and CodeNarc's own `codenarc-disable` / `codenarc-enable` / `codenarc-disable-line` comments and `@SuppressWarnings('Rule')` / `@SuppressWarnings(['A', 'B'])` (with `'all'` and `'CodeNarc'`) on a declaration or import, so projects moving from CodeNarc keep their suppressions. Suppressed reports are left out of every output, the exit status, `--lint --fix` and the language server. `UnusedSuppression` (off by default) reports a suppression that matches nothing.
- `// groovyfmt: off` to `// groovyfmt: on` keeps those lines exactly as they are when formatting; the rest of such a file is formatted as with `--lines`.
- A lint baseline: `--lint --write-baseline[=FILE]` records the current violations (default `.groovyfmt-baseline.json`), and `baseline = "..."` in the config or `--baseline FILE` makes `--lint` report only the ones it doesn't hold, exit 0 when nothing else is left, and count stale entries (failing with `--strict`). Entries are keyed by path, rule, a fingerprint of the line's text and an occurrence index, never a line number, so unrelated edits don't disturb them. `--lint --fix` and the language server leave baselined violations alone. A config's `baseline` must stay inside the config's directory (no `..`, not absolute, not through a symlink leading out); the file is read with the same limits as sources.

### Changed

- `--lint --fix` also removes an `ImportFromSamePackage` import line (not when the file declares a class of the same name). `UnnecessaryGroovyImport` is reported but never removed: the import can be what beats a class of the same name in the package, which one file can't show.
- `--lint` text output ends each violation `--lint --fix` would fix with ` (fixable)` (`UnusedImport`, `DuplicateImport` and `UnnecessarySemicolon`; an import sharing its line with anything but a `;` isn't fixable). The `github` format is unchanged.
- The grammar is vendored: its generated C sources live in `grammar/` (from the tree-sitter-groovy fork at the same commit as before, `65a9b34`) and `build.rs` compiles them, replacing the git dependency on the fork. groovyfmt now builds from this repository alone, so `cargo install --locked --git` fetches one repository and the crate can be packaged for crates.io. Output is unchanged: formatting and `--lint` give byte-identical results on the 23,766-file corpus and 78 trial repositories. `scripts/update-grammar.sh` updates `grammar/` from a grammar checkout.
- The grammar pin moves to a newer `groovyfmt-base` of the tree-sitter-groovy fork. Files skipped for a parse error go from 117 to 85 on the 23,766-file corpus, from 21 to 15 across the 13 repositories, from 26 to 23 across the 21 more, and from 48 to 6 across 41 more repositories (5,029 files). Newly accepted: `def` before a class or interface (`def class X`, `def static class X`), `def final x = 1` and `def Object x` parameters; `new`, `switch`, `in` and `static` where they are names (`[switch: 'on']`, `in.property`, `static.unused = { }`, `yield()`); a comparison right after a name where type arguments could start (`if ((value>0)&&(value<99))`, `i<n ? a : b`); slashy strings with `\\/` (`~/:\\/\\/.+/`); quoted command names (`'x:title' lang: 'en', 'text'`, `'CatchThrowable' priority: 1`); a call chained onto a call (`a(x) or(b(y))`, `(page.list 0 isEmpty())`); `assertEquals (-1), x`, `visibilityOf(el modalBy)` and `def api = toApi 'A': src`; Groovy 5 and 6 forms (`for await`, `for (int i, v in list)`, `case Integer i when i > 0 ->`, `??`, `??=`); spaced and annotated type arguments (`(List <T>) x`, `Closure <V> v)`, `Arrays. < T > asList(a)`, `String @A []`, `implements @A I`); nested array initializers and `@Target({A, B})`; script variables with modifiers (`public static final long X = 1`), `Object a = f(), b`, `def (head, *tail) = l`, `(1..5)[*1..3]`, `[][]`; `assert` and labels inside `${}`; files starting with two byte order marks; `x .42`; and `else` is now always a keyword, so `if (a) a b` followed by `else` on the next line keeps its `else`.
- Each thread reuses one parser instead of creating one per parse (two to four per file): about 2% less CPU time on the 23,766-file corpus (`--stats`, 44.4 s user against 45.2 s, mean of 5 runs each).

### Fixed

- `UnusedImport` no longer reports an annotated import (`@Library('lib') import x`, `@Grab('g:a:v') import y`): the import is there to carry the annotation, which loads the library. A duplicate annotated import is still reported but not fixable. Across the corpus and the 78 trial repository directories this removes 1 report.
- `UnnecessarySemicolon` no longer reports a `;` before a line starting with `++` or `--`: without it, `a[0]` then `++n` reads as `a[0]++` then `n` (bigtop `TestBlockRecovery`). This removes 1 report across the same code.
- A body's `{` on a line of its own (`void f()` then `{`, the Allman style) lines up with its declaration or statement, as its `}` and its first statement already did, instead of being indented as a continuation. Of the files that parsed cleanly before, 657 across the corpus and the 75 repositories change, every changed line one of those `{` lines moving out one step.
- A line starting with a map key or named argument called `else`, `catch` or `finally` (`[` then `else: 1,`) keeps its indent instead of moving to the level of the line holding the `[` or `(`. Across the corpus and the 34 trial repositories no file has that shape; one GPars file changes because the grammar reads its `else` (after `if (follower) follower value`) as a name, and that `else` block now lines up with its `if` instead of sitting one level left of it.
- Formatting a file whose name is close to the 255-byte limit no longer fails with `File name too long`: the temporary file beside it now has a short name of its own instead of one built from the file's name.
- A worker thread that dies outside the per-file panic guard now turns each of its files into an `internal error, please report` error. Before, its results were dropped, the list came back short and later results could be reported against the wrong files.
- Command-line parsing: a flag that takes no value rejects one (`--check=false` used to turn check on), and `--stdin` with path arguments is an error instead of ignoring the paths (name the buffer with `--stdin-filepath`).
- `UnusedImport` no longer reports a class used only inside `${...}` that the grammar leaves as plain string text, as in a `"""` string holding `"${TextUtil.escapeString(path)}"` (common in Gradle's integration tests). Across the corpus and the 34 repositories this removes 97 false reports.
- `UnusedImport` checks comments for the name as a whole word, so `// Listing` no longer counts as a use of `List`. This adds 29 reports across the corpus and the 34 repositories, each an import whose name appears nowhere else as a word (`import org.gradle.api.Project` next to `ProjectBuilder`). Comment text used to be searched once per import, which took 10 s on a 5 MB file with 30,000 imports; it now takes under 1 s.
- `UnnecessarySemicolon` no longer reports a `;` before a line starting with `{`: without it the closure on that line becomes an argument of the statement before (`new DataflowVariable();` then `{-> ... }.callTimeoutAsync(t)` in GPars).
- `AssignmentInConditional` treats an assignment in extra parentheses, `if ((m = matcher(s)))`, as meant, as GCC and ESLint do.
- `ComparisonWithSelf` (off by default) no longer reports a comparison inside a GORM where query (`Book.where { title == title }`, `@Where({ ... })`), where the left side is the domain property and the right a variable.
- `DuplicateCaseStatement` treats `case 'a':` and `case "a":` as the same label, as `DuplicateMapKey` already did for keys.

## 0.8.0 (2026-11-10)

### Changed

- The grammar pin moves to a newer `groovyfmt-base` of the tree-sitter-groovy fork. On the 23,766-file corpus, files skipped for a parse error go from 316 to 117; across 13 open source repositories outside the corpus, from 137 to 21; across 21 more repositories (5,938 files), from 134 to 26. Newly accepted: `var`, `pipeline` and `trait` as names (`var.set(1)`, `{ var -> }`, `Pipeline pipeline = p`, `pipeline.stages << s`), generic types as values (`Mock(Supplier<Long>)`, `ArrayList<Job>.class`) and after a space in declarations (`Map <String, X> m = [:]`), dotted generic and array types after `as`, command calls whose first argument starts with `new`, `null`, `!`, `~` or a dotted name or is an operator expression or list (`respond new Foo(), model: m`, `println it.name`, `assertTrue x instanceof Y, 'msg'`, `assertEquals [:], m`), command calls in parentheses (`(el searchBy).click()`, `return (run service: 'x')`), anonymous class bodies and instance initializers, `instanceof` pattern variables, slashy strings starting with a space or spanning lines, `\` line continuations, `"\${x}"` escapes in shell text inside `"""` strings, annotated, `final` and `def`-typed closure parameters, `default` methods, annotated quoted method names (`@Unroll 'a feature'() { }`), script methods with modifiers and no return type (`private deploy(script) { }`), annotations in type arguments and after `extends` and `new`, annotated enum constants, `map.(key)`, `final def (a, b)`, `catch (final E e)`, `try (parser)`, `while (--x);`, `... args`, `.5`, Unicode identifiers and `[*  : m]`.
- Some files that already parsed now format differently because the grammar reads them more accurately. An anonymous class body (`new Foo(a,` then `b) {`) is indented from the line the `new` starts on, like a class body, instead of from the line of its `{`; an `else` after `if (c) reply m.reverse()` lines up with its `if` instead of being read as a statement named `else`; annotated closure parameters and enum constants, and a statement after `x as a.b.C<T>`, are no longer indented as continuations. Of the files that parsed cleanly before, 23 across the corpus and the 13 repositories (and 2 in the 21 more) now format differently: 33 lines move in and 74 move out, all in those cases. Files that parsed cleanly before still parse.

### Fixed

- `UnnecessarySemicolon` no longer reports the `;` that is an empty `while` body (`while (it.next());`), which the grammar now parses: removing it would make the next statement the loop body.

## 0.7.0 (2026-11-10)

### Changed

- The grammar pin moves to a newer `groovyfmt-base` of the tree-sitter-groovy fork. On the 23,766-file corpus, files skipped for a parse error go from 930 to 316; across 13 open source repositories outside the corpus, from 508 to 137. Newly accepted: array types as values (`byte[].class`, `getBean(String[], x)`, `String[]::new`), a command call as the value of a declaration or assignment (`def r = sh returnStdout: true, script: 'x'`, `x = foo bar`), named arguments on the line after a comma, `//` and `/*` inside a GString, statements in a GString interpolation (`${x.replace 'a', 'b'}`, `${-> x}`), annotations after modifiers (`static @Rule TestName name`, `final @Delegate Map m`), `record` as a name, `def String name`, uninitialized `List<String> x` locals, closure parameter defaults and varargs, `private "a feature"()`, `f(*: m)`, `map['a', 'b']`, `public @interface`, `enum E implements I`, enum constant bodies, `case 1, 2 ->`, and generic types as annotation arguments.
- Some files that already parsed now format differently because the grammar reads them more accurately. A line that starts with a name or `(` after a complete statement starts a new statement: `x` followed by `bar = 1` used to be read as one declaration typed by `x`, and `if (c) return` took the next line as its value, so the second line was indented as a continuation (`classes.setFrom preparePluginValidationClasses` followed by `enableStricterValidation = true` did this). Fields and comments after an uninitialized typed field are no longer indented as continuations either, and an `else` after `if (c) a.b key` lines up with its `if`. Of the files that parsed cleanly before, 513 across the corpus and the 13 repositories now format differently: 2,826 lines move out to the level of their block, and 3 lines (two `else` lines and one `else` body) move in under their `if`. No statement is indented as a continuation. Files that parsed cleanly before still parse.

## 0.6.0 (2026-11-10)

### Added

- `use_tabs` config option: indent with tabs instead of spaces. Indentation is still worked out in columns, with a tab `indent` columns wide, and each full tab width is written as a tab, so `continuation_indent` keeps its meaning (the default gives continued lines one extra tab; `continuation_indent = 8` with `indent = 4` gives two). On spring-boot, which indents with tabs, it cuts the first-run diff from 760 files to 97. Space-indented output is unchanged.
- `--suggest-style`: format the files in memory under six indent styles (the defaults, `indent = 2`, `use_tabs = true`, `continuation_indent = 8`, and two combinations), print the config lines for the one that leaves the most files unchanged (a tie goes to the one changing fewer lines, then to the defaults, then to the simpler style), and show what each would change. Nothing is written. On ratpack it suggests `indent = 2`, on spring-boot `use_tabs = true`, on OpenBoxes `continuation_indent = 8`, and on geb it reports that the defaults fit.

### Changed

- The grammar pin moves to a newer `groovyfmt-base` of the tree-sitter-groovy fork, which parses many more files. On the 23,766-file corpus, files skipped for a parse error go from 2,827 to 930; across 13 open source repositories outside the corpus, from 1,488 to 508. Newly accepted: annotated script and field declarations (`@Field String NAME = 'x'`, Spock's `@Shared log = []`), parenthesis-free calls with several arguments, quoted named-argument keys or a dotted receiver (`bind Foo, Bar`, `attributes 'Main-Class': m`, `script.writeFile file: f, text: t`), array creation (`new byte[10]`, `new String[] { 'a' }`), Java lambdas, nested annotations as annotation values, typed and def-less multiple assignment, `assert e, message`, `def static`, `def <T> T f()`, bodiless untyped methods, annotation element defaults, `synchronized` blocks, `?.@` and `*.@`, `[*a, *b]`, `System::'print'`, `Collections.<String>emptyList()`, and annotations on `package` and `import`.
- Some files that already parsed now format differently because the grammar reads them more accurately. A `(` or a string on the line after an expression starts a new statement instead of continuing it (`println 'x'` followed by `(1..n).each { }`), so the next line is no longer indented as a continuation. Files that parsed cleanly before still parse. Statement keywords can no longer be read as names, so `List ids = (List) items.ids` followed by `if (ids) {` keeps the `if` at statement level, and a cast's value must start on the line of its `)`, so `x = (e.user)` followed by a statement on the next line no longer indents that statement as a continuation.

## 0.5.0 (2026-11-10)

Most of this release comes from a second full audit (`docs/audit-2026-11-09-full.md`). groovyfmt runs in CI on pull-request content, so these matter:

### Security

- File names and lint messages can no longer inject the older `##[command]` GitHub Actions workflow syntax, which the runner accepts anywhere in a line (`##[add-mask]`, `##[stop-commands]`, `##[error]`). Every printed path, message and panic report shows `##[` as `##\[`.
- A symlink named on the command line stays a symlink: the file it points to is formatted, through any chain of links, and reports name the link as typed. Before, the link was replaced by a formatted regular file and its target left untouched. A link whose target matches `exclude` is skipped, and in write mode a named link, to a file or a directory, whose target is outside the working directory is an error (exit 2) and nothing is rewritten through it, so `groovyfmt *` in an untrusted checkout can't write through a committed link to files elsewhere; `--check` and `--lint` still read such a link. Arguments that are not themselves links, such as `../other-project`, are unaffected.
- A file is only written if its path still names the file that was read. If it was replaced by another file or a symlink in between, the write fails with `file changed while formatting` (exit 2) and nothing is written; before, the rename replaced whatever was at the path. Edits made to the same file in between are not detected.
- Formatting a run of indented comments was cubic in its length (4,000 lines took over two minutes) and long blocks were superlinear. The indent pass now moves one tree cursor forward through the file instead of looking up each line's node, parents and previous siblings from the root: 4,000 comment lines take 0.01 s, and an 800,000-line file 5.7 s instead of 30 s.
- In-place formatting and `--check` no longer hold every changed file's new text in memory until the run ends. Each worker writes the file, or for `--check` only notes that it changed, as soon as it is formatted.

### Added

- `--stdin-filepath <path>` (with `--stdin`): find the config file by walking up from that path's directory, as if formatting the file on disk, and use the path as the name in error messages and `--output-format github` annotations. The file need not exist. If the path matches `exclude`, stdin is written back unchanged and the exit status is 0.
- `exclude = [...]` config option: glob patterns, relative to the config file's directory, for files and directories to skip on top of the built-in list. `*` and `?` match within a path segment, `**` across segments. Excluded directories are not descended into, and excludes also apply to files named on the command line.

### Changed

- Each file is now governed by the nearest `.groovyfmt.toml` / `groovyfmt.toml` above the file itself, not the one above the working directory. `groovyfmt --check ../proj` used to apply the working directory's config (or the defaults) to `proj` and report files formatted under `proj`'s own config as needing changes, and write mode re-indented them; a subproject with its own config was formatted by the root's config when run from the root. A nested config replaces its parent's entirely, nothing is merged. Its `exclude` and `[lint]` settings apply inside its directory, and the parent's `exclude` still decides whether that directory is searched (a config inside an excluded directory is never read). That parent exclusion also covers files named on the command line, `--stdin-filepath`, and runs started inside the excluded directory, which used to see only the nested config; `--config` overrides it. A file outside the working directory no longer picks up the working directory's config. `--config` still applies one file to everything and `--indent` still overrides the indent; `--rules` and `--stdin` without `--stdin-filepath` still use the working directory's config. A config file that fails to parse stops the run (exit 2) only when a file or directory it governs is reached. `-v` prints one `config:` line per config in use. (M5)
- The Linux arm64 release binary is now a static musl build, like the x86_64 one, so it runs without glibc (Alpine, Amazon Linux 2, RHEL 8, Debian 11, Ubuntu 20.04). Its asset is now named `groovyfmt-<tag>-aarch64-unknown-linux-musl.tar.gz` instead of `...-aarch64-unknown-linux-gnu.tar.gz`.
- The minimum supported Rust version is 1.90 (`rust-version` said 1.85, which can't build the tree-sitter dependencies). CI now runs the tests on 1.90.0.
- A release tag now publishes only if it matches the Cargo.toml version, is on `main`, has a CHANGELOG heading, and fmt, clippy, the tests and a build and smoke test of every release binary pass on the tagged commit. All four release targets are also built and run on every pull request.

### Fixed

- UnusedImport no longer reports a class used only through a brace-less GString interpolation such as `"$Name"` or `"$Name.CONST"`; removing the import as advised broke the code.
- Formatting a file in place keeps its owner and group (root formatting a bind-mounted checkout used to leave every changed file owned by root) and keeps its hard links: a file with more than one link, or whose owner can't be kept, is overwritten in place instead of replaced by a renamed temporary file.
- A file named more than once, directly or through overlapping arguments (`groovyfmt . src`, `A.groovy ./A.groovy`, `sub/../A.groovy`), is formatted and reported once. Each in-place write uses its own temporary file name, and a failed write no longer deletes a file that already had that name.

## 0.4.0 (2026-11-09)

From a full audit (`docs/audit-2026-11-09.md`). groovyfmt runs in CI on pull-request content, so these matter:

### Security

- Symlinks inside searched directories are no longer followed. A link cycle used to hang the run, and a link out of the tree could make groovyfmt read or rewrite files elsewhere.
- A file name starting with `::` can no longer inject a GitHub Actions workflow command into the log.
- Deeply nested input no longer crashes `--lint` with a stack overflow, and no longer makes the formatter's output grow quadratically.
- FIFOs, device files and files over 10 MB are skipped.
- In-place writes are atomic (temporary file plus rename, permissions kept), so a crash can't leave a truncated file, and a file swapped for a symlink mid-run is replaced rather than written through. Read-only files are left alone.

### Added

- `continuation_indent` config option: the indent for arguments, list and map literals, and continued lines, separate from block indentation. Set it to 8 for IntelliJ-formatted code.

### Parsing

- A `[` that starts a new line begins a list or map instead of subscripting the line above, so Grails controller actions ending in `[model: value]` parse. Also `final` method parameters, traits with `implements`, and subscripts as later arguments of parenthesis-free calls. Corpus coverage 85.6% to 88.1%; OpenBoxes (a Grails app outside the corpus) 88% to 95.6%.

### Fixed

- `indent_after_labels` was cubic in block length (221 s for a 20,000-line block, now 0.24 s), and treated any label, not just Spock's, as opening a block.
- Mixed line endings are kept per line instead of converting the whole file to CRLF.
- Lint columns count characters, not bytes, so annotations land in the right place after non-ASCII text.
- A crash while processing one file is reported as an error for that file (exit 2) instead of aborting the run; `| head` no longer panics; unreadable directories exit 2.
- The formatter's safety check now compares string fragments exactly, closing a blind spot for whitespace before `${…}` inside GStrings.

## 0.3.0 (2026-11-09)

### Added

- `indent_after_labels` config option: indent the statements of a Spock `given:` / `when:` / `then:` block one level under the label. grails-core uses this style in about half its specs; the default stays level with the label.

### Fixed

- An annotation followed by a trailing comment (`@Requires(x) // why`) no longer pushes the declaration and its body one level right.
- A `{` body whose declaration or statement wraps onto continuation lines (multi-line parameters, conditions, multi-catch) is indented from the line the declaration starts on.
- `//` comments at column 0 stay there, as IntelliJ does (commented-out code, doc-snippet tag markers).
- A file that isn't valid UTF-8 is skipped with a message instead of failing the whole run.
- Empty and whitespace-only files format to an empty file instead of a single newline.

## 0.2.0 (2026-11-09)

### Added

- Eleven lint rules from CodeNarc's basic set: EmptyIfStatement, EmptyElseBlock, EmptyTryBlock, EmptyFinallyBlock, EmptyWhileStatement, EmptyForStatement, DuplicateMapKey, DuplicateCaseStatement, AssignmentInConditional, ConstantIfExpression, and ComparisonWithSelf (off by default).
- Nested type declarations (`static class`, member `interface`, `trait`, `record`, `@interface`) now parse: corpus coverage 80.9% to 85.6%.

## 0.1.0 (2026-11-09)

First release: whitespace-only formatter with a token-equality safety check, `--check`, `--stdin`, `--lint` with five rules, `.groovyfmt.toml`, GitHub Actions annotations, and prebuilt binaries for Linux and macOS.
