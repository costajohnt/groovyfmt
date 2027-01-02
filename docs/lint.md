# Lint

`groovyfmt --lint` has 422 rules, 92 of them on by default. `groovyfmt --rules` lists them with their state under the config that applies, and `groovyfmt --explain <Rule>` prints a rule's description, why it matters, flagged code and a fixed version, whether `--lint --fix` fixes it, and the `.groovyfmt.toml` lines to turn it off (or on).

The general rules are named after their [CodeNarc](https://codenarc.org/) equivalents, so existing configurations map across. The Jenkins, Gradle and Spock rules catch, in milliseconds, mistakes those tools otherwise report only when a build runs.

Files that don't parse are not linted, which keeps false positives out.

Turn a rule on or off in the `[lint]` table of [`.groovyfmt.toml`](configuration.md). Coming from CodeNarc, `groovyfmt --import-codenarc` writes that table for you ([migrating from CodeNarc](#migrating-from-codenarc)).

## Presets

`extends` in the `[lint]` table names the presets to start from. Without it, that is `["recommended"]`.

| Preset | Turns on |
|---|---|
| `recommended` | the rules marked on in the tables below |
| `all` | every rule |
| `gradle` | every rule named `Gradle...` ([Gradle build scripts](#gradle-build-scripts)), including the ones off by default |
| `jenkins` | every rule named `Jenkins...` ([Jenkinsfiles](#jenkinsfiles)) |
| `spock` | every rule named `Spock...` ([Spock specifications](#spock-specifications)), including the ones off by default |

```toml
[lint]
extends = ["recommended", "gradle"]
GradleDependencyParentheses = false
UnnecessaryGString = true
```

A rule is on when any preset named holds it, and a rule's own setting always wins. A rule in none of them is off, so `["jenkins"]` checks only pipelines, and `[]` turns everything off but the rules the table names.

A preset is defined by what it covers, not by a fixed list. A new groovyfmt version can add rules to any of them, `recommended` included, so an upgrade can report more. To keep an upgrade from failing a build, pin the groovyfmt version, use a [baseline](#baseline), or list the rules yourself under `extends = []`. An unknown preset name is an error, also in a config written for a newer version, since leaving it out would turn its rules off.

`groovyfmt --rules` ends a line with what in the config decides the rule's state, and with the severity when it isn't a warning. A line without brackets is at its default:

```console
$ groovyfmt --rules
on   UnusedImport           import whose name (or alias) never appears in code or as a word in a comment [error, config]
off  DeadCode               ... [in no preset used]
on   GradleDynamicVersion   ... [preset gradle]
```

There is no preset for moving to Gradle 9. The rules that report Gradle 9 removals run only when the wrapper pins Gradle 9 or later, and those are already in `recommended`.

## Severity and the exit status

A rule in the `[lint]` table is `false`, `true`, a severity, which also turns it on, or a table of [options](#options):

```toml
[lint]
DeadCode = "error"
UnnecessaryGString = "info"
UnusedImport = true         # the same as "warning"
fail_on = "warning"         # "error", "warning", "info" (the default) or "none"
```

`true`, and a rule left at its default, is a warning. `--lint` exits 1 when a violation is at least as severe as `fail_on`. The default is `"info"`, the lowest, so any violation fails. `--fail-on <level>` overrides every config's `fail_on`; without it, each file is judged by its own config.

Violations below the level are still reported, in every format, and the summary says how many there are. A severity never hides anything: turn a rule off, [suppress](#suppressing-reports) a report or use a [baseline](#baseline) for that.

```console
$ groovyfmt --lint --fail-on error
src/A.groovy:4:1: UnusedImport: The [b.C] import is never referenced (fixable)
src/A.groovy:9:9: UnnecessaryGString: The String 'x' can be wrapped in single quotes instead of double quotes (info) (fixable)
2 violations in 1 files (UnnecessaryGString 1, UnusedImport 1), 1 warning, 1 info, 2 below the fail level
```

The text output marks an error or an info after the message and leaves a warning unmarked, so lines keep the shape `path:line:col: Rule: message` that scripts and CI problem matchers read, and output doesn't change until a config sets a severity. [Output formats](output-formats.md) says how the others carry it.

- `--lint --fix` fixes violations of every severity. With `--diff`, which writes nothing, one that would be fixed still counts for the exit status.
- A baseline holds a violation whatever its severity, and doesn't record the severity, so changing one doesn't make old violations new.
- With `--strict`, skipped files and stale baseline entries fail the run whatever the level, `"none"` included.
- A file that can't be read or written still exits 2.

## Options

A rule that takes settings has them in an inline table, with an optional `severity`. The table turns the rule on, as a severity does:

```toml
[lint]
UnusedVariable = { ignoreVariableNames = "tmp*", severity = "error" }
EmptyCatchBlock = { ignoreRegex = 'ignored?|handled' }
CatchException = { doNotApplyToClassNames = "*Spec,*Test" }
```

The names and their meaning are CodeNarc's. An option a rule doesn't have, a value of the wrong type and a regular expression that can't be read are config errors that name the rule and the option. `groovyfmt --explain <Rule>` lists a rule's options, and `--rules` ends the line of a rule that has any with what they are set to, defaults included.

The rules on [sizes and complexity](#sizes-and-complexity) and on [what a project rules out](#what-a-project-rules-out) can have several settings, each a table in a list. Each looks for its own, in the files and classes it is for:

```toml
[lint]
LineLength = [
    { length = 120, doNotApplyToFileNames = "*Spec.groovy" },
    { length = 160, applyToFileNames = "*Spec.groovy" },
]
IllegalRegex = [
    { regex = '\bprintln\b', violationMessage = "use the logger" },
    { regex = 'Thread\.sleep', applyToClassNames = "*Test" },
]
```

A list has at most 100 tables. The rule has the highest severity that one of them sets.

Every rule takes these:

| Option | What it does |
|---|---|
| `applyToFileNames` | report only in files with these names; a list with a `/` in it is compared with the whole absolute path |
| `doNotApplyToFileNames` | don't report in files with these names |
| `applyToFilesMatching` | report only in files whose whole absolute path matches this regular expression |
| `doNotApplyToFilesMatching` | don't report in files whose whole absolute path matches this one |
| `applyToClassNames` | report only in classes with these names, with or without the package. A class in another is `Outer$Inner`, and code outside of any class is in the class of the script, which has the file's name |
| `doNotApplyToClassNames` | don't report in classes with these names |
| `violationMessage` | the message to report instead of the rule's own, at most 300 characters |

Some rules leave out test files themselves (FileCreateTempFile, InsecureRandom, UnusedObject). These options leave out more, and don't bring those back.

These rules have options of their own:

| Rule | Option | Default | What it does |
|---|---|---|---|
| EmptyCatchBlock | `ignoreRegex` | `_\|expected\|ignored?\w*` | leave out a `catch` whose parameter's whole name matches |
| UnusedPrivateField | `ignoreFieldNames` | | fields to leave alone, besides `serialVersionUID` and `serialPersistentFields` |
| UnusedPrivateField | `ignoreClassesAnnotatedWithNames` | | annotations whose classes to leave alone, besides `Entity` and the others that read fields |
| UnusedVariable | `ignoreVariableNames` | | variables to leave alone, besides `_`, `ignore` and `ignored` |
| UnusedMethodParameter | `ignoreRegex` | `ignore\|ignored` | parameters to leave alone, when some part of the name matches |
| UnusedMethodParameter | `ignoreClassRegex` | `.*Category` | classes to leave alone, when the whole name matches |
| UnusedPrivateMethodParameter | `ignoreRegex` | `ignore\|ignored` | parameters to leave alone, when some part of the name matches |
| BuilderMethodWithSideEffects | `methodNameRegex` | `create.*\|make.*\|build.*` | the names, as a whole, of methods that read as if they returned something |
| AbstractClassName | `regex` | | what the whole name has to match |
| ClassName | `regex` | `([A-Z]\w*\$?)*` | what the whole name has to match |
| FieldName | `regex` | `[a-z][a-zA-Z0-9]*` | what the whole name has to match |
| FieldName | `staticRegex` | | what a static one has to match instead |
| FieldName | `finalRegex` | | what a final one has to match instead |
| FieldName | `staticFinalRegex` | `[A-Z][A-Z0-9_]*` | what a static final one has to match instead |
| FieldName | `privateStaticFinalRegex` | | what a private static final one has to match instead |
| FieldName | `ignoreFieldNames` | `serialVersionUID` | names to leave alone |
| InterfaceName | `regex` | | what the whole name has to match |
| MethodName | `regex` | `[a-z]\w*` | what the whole name has to match |
| MethodName | `ignoreMethodNames` | | names to leave alone |
| PackageName | `regex` | `[a-z]+[a-z0-9]*(\.[a-z0-9]+)*` | what the whole name has to match |
| PackageName | `packageNameRequired` | `false` | whether to report a file without a package |
| PackageNameMatchesFilePath | `groupId` | | what the packages of the project start with (`org.example`) |
| ParameterName | `regex` | `[a-z][a-zA-Z0-9]*` | what the whole name has to match |
| ParameterName | `ignoreParameterNames` | | names to leave alone |
| PropertyName | `regex` | `[a-z][a-zA-Z0-9]*` | what the whole name has to match |
| PropertyName | `staticRegex` | | what a static one has to match instead |
| PropertyName | `finalRegex` | | what a final one has to match instead |
| PropertyName | `staticFinalRegex` | `[A-Z][A-Z0-9_]*` | what a static final one has to match instead |
| PropertyName | `ignorePropertyNames` | | names to leave alone |
| VariableName | `regex` | `[a-z][a-zA-Z0-9]*` | what the whole name has to match |
| VariableName | `finalRegex` | | what a final one has to match instead |
| VariableName | `ignoreVariableNames` | | names to leave alone |
| AbcMetric | `maxMethodAbcScore` | `60` | the highest score of a method |
| AbcMetric | `maxClassAverageMethodAbcScore` | `60` | the highest average of a class's methods; 0 for any |
| AbcMetric | `maxClassAbcScore` | `0` | the highest score of a class; 0 for any |
| AbcMetric | `ignoreMethodNames` | | methods to leave alone; a constructor is `<init>` |
| ClassSize | `maxLines` | `1000` | the most lines of a class |
| CyclomaticComplexity | `maxMethodComplexity` | `20` | the highest complexity of a method |
| CyclomaticComplexity | `maxClassAverageMethodComplexity` | `20` | the highest average of a class's methods; 0 for any |
| CyclomaticComplexity | `maxClassComplexity` | `0` | the highest complexity of a class; 0 for any |
| CyclomaticComplexity | `ignoreMethodNames` | | methods to leave alone; a constructor is `<init>` |
| LineLength | `length` | `120` | the most characters of a line. Where the config sets `max_line_length`, that is the default |
| LineLength | `ignoreImportStatements` | `true` | whether to leave out `import` lines |
| LineLength | `ignorePackageStatements` | `true` | whether to leave out `package` lines |
| LineLength | `ignoreLineRegex` | | leave out the lines that match as a whole |
| MethodCount | `maxMethods` | `30` | the most methods of a class |
| MethodSize | `maxLines` | `100` | the most lines of a method |
| MethodSize | `ignoreMethodNames` | | methods to leave alone; a constructor is `<init>` |
| NestedBlockDepth | `maxNestedBlockDepth` | `5` | the deepest nesting |
| NestedBlockDepth | `ignoreRegex` | `.*(b\|B)uilder` | calls to leave alone with all that is in them, by the whole name of what they are on |
| ParameterCount | `maxParameters` | `5` | the most parameters of a method |
| ParameterCount | `ignoreOverriddenMethods` | `true` | whether to leave out methods with `@Override` |
| IllegalClassMember | `illegalFieldModifiers` | | what no field may have: sets of modifiers, with a comma between two sets and a space between the modifiers of one (`public, static final`) |
| IllegalClassMember | `allowedFieldModifiers` | | what every field has to have one of |
| IllegalClassMember | `illegalPropertyModifiers` | | what no property may have |
| IllegalClassMember | `allowedPropertyModifiers` | | what every property has to have one of |
| IllegalClassMember | `illegalMethodModifiers` | | what no method may have |
| IllegalClassMember | `allowedMethodModifiers` | | what every method has to have one of |
| IllegalClassMember | `ignoreMethodNames` | | methods to leave alone |
| IllegalClassMember | `ignoreMethodsWithAnnotationNames` | | annotations whose methods to leave alone |
| IllegalClassReference | `classNames` | | classes, with the package where the code has it |
| IllegalPackageReference | `packageNames` | | packages |
| IllegalRegex | `regex` | | what no part of a file may match |
| IllegalString | `string` | | what no file may have in it |
| IllegalSubclass | `superclassNames` | | classes, with the package where the code has it |
| RequiredRegex | `regex` | | what some part of every file has to match |
| RequiredString | `string` | | what every file has to have in it |
| ClassEndsWithBlankLine | `blankLineRequired` | `true` | `false`: report a blank line there instead of a missing one |
| ClassEndsWithBlankLine | `ignoreInnerClasses` | `false` | leave classes in other classes alone, and those without a name |
| ClassEndsWithBlankLine | `ignoreSingleLineClasses` | `true` | `false`: with `blankLineRequired`, report classes on one line as well |
| ClassStartsWithBlankLine | `blankLineRequired` | `true` | `false`: report a blank line there instead of a missing one |
| ClassStartsWithBlankLine | `ignoreInnerClasses` | `false` | leave classes in other classes alone, and those without a name |
| ClassStartsWithBlankLine | `ignoreSingleLineClasses` | `true` | `false`: with `blankLineRequired`, report classes on one line as well |
| TrailingComma | `checkList` | `true` | look at lists |
| TrailingComma | `checkMap` | `true` | look at maps |
| TrailingComma | `ignoreSingleElementList` | `true` | leave lists of one element alone |
| TrailingComma | `ignoreSingleElementMap` | `true` | leave maps of one entry alone |
| BracesForClass | `sameLine` | `true` | `false`: ask for the `{` on a line of its own instead |
| BracesForForLoop | `sameLine` | `true` | `false`: ask for the `{` on a line of its own instead |
| BracesForIfElse | `sameLine` | `true` | `false`: ask for the `{` on a line of its own instead |
| BracesForIfElse | `validateElse` | `false` | look at `else` as well |
| BracesForIfElse | `elseOnSameLineAsClosingBrace` | | with `validateElse`: whether `else` goes on the line of the `}` before it; as `sameLine` unless set |
| BracesForIfElse | `elseOnSameLineAsOpeningBrace` | | with `validateElse`: whether the `{` goes on the line of the `else`; as `sameLine` unless set |
| BracesForMethod | `sameLine` | `true` | `false`: ask for the `{` on a line of its own instead |
| BracesForMethod | `allowBraceOnNextLineForMultilineDeclarations` | `false` | with `sameLine`: leave a `{` on a line of its own after a declaration of several lines |
| BracesForTryCatchFinally | `sameLine` | `true` | `false`: ask for the `{` on a line of its own instead |
| BracesForTryCatchFinally | `validateCatch` | `false` | look at `catch` as well |
| BracesForTryCatchFinally | `catchOnSameLineAsClosingBrace` | | with `validateCatch`: whether `catch` goes on the line of the `}` before it; as `sameLine` unless set |
| BracesForTryCatchFinally | `catchOnSameLineAsOpeningBrace` | | with `validateCatch`: whether the `{` goes on the line of the `catch`; as `sameLine` unless set |
| BracesForTryCatchFinally | `validateFinally` | `false` | look at `finally` as well |
| BracesForTryCatchFinally | `finallyOnSameLineAsClosingBrace` | | with `validateFinally`: whether `finally` goes on the line of the `}` before it; as `sameLine` unless set |
| BracesForTryCatchFinally | `finallyOnSameLineAsOpeningBrace` | | with `validateFinally`: whether the `{` goes on the line of the `finally`; as `sameLine` unless set |
| ElseBlockBraces | `bracesRequiredForElseIf` | `false` | report `else if` as well, without a fix |
| UnnecessaryConstructor | `ignoreAnnotations` | `true` | leave out a constructor with an annotation, such as `@Inject` |
| UnnecessaryIfStatement | `checkLastStatementImplicitElse` | `true` | also report an `if` without `else` whose other answer is the statement after it, the last of the block |
| ClassJavadoc | `applyToNonMainClasses` | | look at every class that isn't in another one, not only the one named as its file |
| ClosureAsLastMethodParameter | `ignoreCallsToMethodNames` | | methods whose calls to leave alone |
| FieldTypeRequired | `ignoreFieldNames` | | fields to leave alone |
| MethodParameterTypeRequired | `ignoreMethodParameterNames` | | parameters to leave alone |
| MethodReturnTypeRequired | `ignoreMethodNames` | | methods to leave alone |
| MisorderedStaticImports | `comesBefore` | `true` | `false`: static imports go after the others |
| NoDef | `excludeRegex` | | names to leave alone, when the whole name matches |
| NoWildcardImports | `ignoreImports` | | leave imports that aren't static alone |
| NoWildcardImports | `ignoreStaticImports` | | leave static imports alone |
| VariableTypeRequired | `ignoreVariableNames` | | variables to leave alone |
| DuplicateNumberLiteral | `ignoreNumbers` | `0,1` | numbers to leave alone, separated by commas |
| DuplicateNumberLiteral | `duplicateNumberMinimumValue` | `0` | the smallest number to report; 0 for all, those below 0 too |
| DuplicateStringLiteral | `ignoreStrings` | | strings to leave alone, separated by `ignoreStringsDelimiter`, with the spaces around them |
| DuplicateStringLiteral | `ignoreStringsDelimiter` | `,` | what separates the strings in `ignoreStrings` |
| DuplicateStringLiteral | `duplicateStringMinimumLength` | `0` | the fewest characters of a string to report |
| UnnecessaryGetter | `checkIsMethods` | `true` | also report `x.isY()` |
| UnnecessaryGetter | `ignoreMethodNames` | | getters to leave alone |
| UnnecessaryObjectReferences | `maxReferencesAllowed` | `5` | how many statements in a row may use the same variable |
| UnnecessaryToString | `checkAssignments` | `true` | also report `String s = x.toString()` |
| IfStatementCouldBeTernary | `checkLastStatementImplicitElse` | `true` | also report an `if` without `else` whose other answer is the statement after it, the last of the block |
| ExplicitCallToAndMethod | `ignoreThisReference` | `true` | leave out a call on `this` |
| ExplicitCallToCompareToMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToDivMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToEqualsMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToGetAtMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToLeftShiftMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToMinusMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToModMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToMultiplyMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToOrMethod | `ignoreThisReference` | `true` | leave out a call on `this` |
| ExplicitCallToPlusMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToPowerMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToPutAtMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToRightShiftMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| ExplicitCallToXorMethod | `ignoreThisReference` | `false` | leave out a call on `this` |
| Instanceof | `ignoreTypeNames` | `*Exception` | types to leave alone |
| JUnitPublicNonTestMethod | `ignoreMethodsWithAnnotations` | `After,AfterAll,AfterClass,AfterEach,Before,BeforeAll,BeforeClass,BeforeEach,Disabled,Ignore,Override,Test,ParameterizedTest` | leave methods with one of these annotations alone |
| JUnitTestMethodWithoutAssert | `assertMethodPatterns` | `assert.*,should.*,fail.*,verify.*,expect.*` | regular expressions for the whole names of methods that check something, separated by commas outside of brackets |
| StatelessClass | `ignoreFieldNames` | | fields to leave alone |
| StatelessClass | `ignoreFieldTypes` | | types of fields to leave alone |
| FactoryMethodName | `regex` | `(build.*\|create.*)` | the names to report |
| GetterMethodCouldBeProperty | `ignoreMethodsWithOverrideAnnotation` | `false` | leave methods with `@Override` alone |
| ImplicitClosureParameter | `allowUsingItAsParameterName` | `false` | leave `{ it -> ... }` alone |
| JUnitPublicProperty | `ignorePropertyNames` | | properties to leave alone |
| PrivateFieldCouldBeFinal | `ignoreFieldNames` | | fields to leave alone |
| PrivateFieldCouldBeFinal | `ignoreJpaEntities` | `false` | leave classes marked `@Entity` or `@MappedSuperclass` alone |
| StaticMethodsBeforeInstanceMethods | `ignoreMethodNames` | | methods to leave alone |
| AbstractClassWithoutAbstractMethod | `enhancedMode` | `false` | leave a class alone that extends an abstract class of the same file |
| PublicMethodsBeforeNonPublicMethods | `ignoreMethodNames` | | methods to leave alone |
| StatelessSingleton | `instanceRegex` | `instance\|_instance` | the names, as a whole, of a field that holds the instance |
| JavadocEmptyAuthorTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptyExceptionTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptyParamTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptyReturnTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptySeeTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptySinceTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptyThrowsTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocEmptyVersionTag | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocMissingExceptionDescription | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocMissingParamDescription | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| JavadocMissingThrowsDescription | `allowMultiline` | `false` | leave a tag alone whose text starts on the line after it |
| GrailsDomainGormMethods | `gormStaticMethodsNames` | `attach,count,create,createCriteria,createQueryMapForExample,delete,deleteAll,discard,eachTenant,execute,executeQuery,executeUpdate,exists,finalize,find,findAll,findAllWhere,findOrCreateWhere,findOrSaveWhere,findWhere,first,get,getAll,ident,insert,instanceOf,isAttached,last,list,load,lock,merge,mutex,proxy,read,refresh,save,saveAll,unsupported,where,whereAny,whereLazy,withCriteria,withDatastoreSession,withNewSession,withNewTransaction,withSession,withStatelessSession,withTenant,withTransaction` | methods to report besides those that `GormEntity` declares |
| GrailsDomainReservedSqlKeywordName | `additionalHibernateBasicTypes` | | more types whose fields get a column of their own, separated by commas |
| GrailsDomainReservedSqlKeywordName | `additionalReservedSqlKeywords` | | more words to report, separated by commas |
| GrailsPublicControllerMethod | `ignoreMethodNames` | | methods to leave alone |
| GrailsStatelessService | `ignoreFieldNames` | `dataSource,scope,sessionFactory,transactional,*Service,grailsApplication,messageSource,lazyInit` | fields to leave alone |
| GrailsStatelessService | `addToIgnoreFieldNames` | | more fields to leave alone |
| GrailsStatelessService | `ignoreFieldTypes` | | types of fields to leave alone |
| SpockIgnoreRestUsed | `specificationClassNames` | | classes to look at whatever they extend, with or without the package |
| SpockIgnoreRestUsed | `specificationSuperclassNames` | `*Specification` | the classes that those to look at extend, as the file writes them |
| UseAssertTrueInsteadOfAssertEquals | `checkAssertStatements` | `false` | also report `assert x == true` and `assert x == false` |

A list of names is one string, separated by commas. In a name `*` stands for any run of characters and `?` for any one character, neither for a `/`, and `**` for any run that may hold a `/`.

Regular expressions have Java's syntax, as CodeNarc's do. Put them in single quotes, in which TOML leaves a `\` alone. They are matched in time linear in the text, so that no pattern can hang a run. That leaves out lookahead and lookbehind (`(?=`, `(?!`, `(?<=`, `(?<!`), backreferences (`\1`), possessive quantifiers and atomic groups (`a*+`, `(?>`), and groovyfmt also doesn't read `\p{...}`, a class inside a class (`[a-z&&[^b]]`), a quantifier after another (`a{2}*`), `\Z`, a `{` after `\R` (`\R{2}`), white space between `(` and `?`, a `\Q\E` with nothing in it and flags other than `i`, `m`, `s` and `x`. Each is an error that says which.

They match what Java's do, but for five things:

- `$` without `(?m)` matches only at the very end of a text, where Java also takes the place before a last line break.
- `^` and `$` with `(?m)` know the line breaks `\n`, `\r` and `\r\n`. Java also has U+0085, U+2028 and U+2029. In a file with one of those, IllegalRegex and RequiredRegex look up to there for such a pattern, and report that they went no further.
- A `^` with `(?m)` that comes after a line break in the pattern (`a\n^`) also matches at the end of a file.
- `\R` in a group that is repeated, as in `(a|\R){2}`, or before a `\n` can take the two characters of one `\r\n` for two line breaks.
- `\b` counts only ASCII letters and digits and `_` as part of a word, as Java does from 19 on. Up to 18 Java also counts letters such as `é`.

## Rules

### General

| Rule | Default | Flags |
|---|---|---|
| UnusedImport | on | an import whose name (or alias) never appears in code (annotations on other imports included, `@Library('x') import ...`) or as a word in a comment; not an annotated import (`@Library`, `@Grab`), which is there for its annotation. The full name `a.b.C` in code is no use of `import a.b.C`. A static import of `getX`, `setX` or `isX` counts as used where the property `x` appears. Fixable |
| DuplicateImport | on | the same import twice; one with an annotation (`@Grab`) makes a later one without it a duplicate. Fixable |
| UnnecessarySemicolon | on | a `;` at the end of a line, unless the next line starts with `{` (without the `;` that closure would become an argument of the statement before), `++` or `--`, or the statement ends in nested type arguments (`x as Map<A, List<B>>;`), after which Groovy 2.4 and 2.5 need it. Not one that is a whole body (`while (it.next());`), nor the only thing after the last label of a `switch` (`default: ;`), which doesn't compile without it on Groovy 3 and later. Fixable |
| EmptyCatchBlock | on | an empty `catch`, unless the parameter is named `_`, `expected` or `ignore...`, as in `ignored2`. CodeNarc's default leaves out only `ignore` and `ignored` |
| EmptyIfStatement | on | an `if` with an empty block |
| EmptyElseBlock | on | an `else` with an empty block |
| EmptyTryBlock | on | a `try` with an empty block |
| EmptyFinallyBlock | on | a `finally` with an empty block |
| EmptyWhileStatement | on | a `while` loop with an empty block; not one whose condition does the work with a call, an assignment or an increment, `while (in.read() != -1) {}` |
| EmptyForStatement | on | a `for` loop with an empty block; not a `for (;;)` loop whose condition calls, assigns or increments, or whose update calls or reads a field (`n = n.next`; counting, `i += 1`, isn't work), as for `while`, and not a for-in loop over anything but a literal (`for (d in data) {}` may be draining an iterator) |
| DuplicateMapKey | on | a map literal with the same constant key twice (`a:` and `'a':` count as the same); the later entry wins |
| DuplicateCaseStatement | on | two `case` labels for the same constant (`'a'` and `"a"` count as the same) |
| AssignmentInConditional | on | `if (x = 1)`, where `==` was probably meant; `while (x = next())` is a common idiom and is exempt, and so are an assignment in extra parentheses, `if ((m = re.matcher(s)))`, and one of a match, `if (m = s =~ re)` |
| AssertMessageAsCondition | on | `assert 'marge', person.name`, where a string or number is the condition and the value to check is only the message, so nothing is checked; not one whose message is a text, `assert 1, 'todo'`, nor `assert false, e.message` |
| ConstantIfExpression | on | an `if` whose condition is a literal, so one branch never runs |
| UnnecessaryGString | off | a double-quoted string with nothing to interpolate (noisy where double quotes are the house style). Fixable |
| UnusedSuppression | off | a `groovyfmt-ignore` comment that suppresses nothing (or names no rule), or a CodeNarc or npm-groovy-lint comment or `@SuppressWarnings` naming a groovyfmt rule it doesn't suppress ([suppressing reports](#suppressing-reports)) |
| ComparisonWithSelf | off | a variable compared with itself, by an operator, `equals` or `compareTo` (Spock equality checks do this on purpose); not inside a GORM where query (`Book.where { title == title }`, `@Where`), where the left side is the domain property |
| DoubleNegative | off | `!!x` or `!(!x)` (`!!x` is a common way to turn a value into a boolean) |
| ForLoopShouldBeWhileLoop | off | `for (; condition;)`, a `for` loop with only a condition (a style preference) |
| ClassNameSameAsFilename | off | a file whose only top-level code is one class, interface, enum, trait or annotation type, named other than the file less its `.groovy` (a naming convention); a file with any other top-level code is a script and isn't checked |
| Groovy24EmptyElement | on | an empty argument, list element or map entry, `foo(a,,b)`, `[a, , b]`, `[a: 1,, b: 2]`: Groovy 2.4 (Hubitat, SmartThings) drops it, and Groovy 3 and later reject the file. It is on by default because the extra comma never does anything, so removing it is safe on every version. The formatter keeps it as written. Fixable |

A block holding only a comment doesn't count as empty. CodeNarc reports one for EmptyIfStatement, EmptyElseBlock, EmptyTryBlock and EmptyCatchBlock.

### Imports

| Rule | Default | Flags |
|---|---|---|
| UnnecessaryGroovyImport | on | an import from `java.lang`, `java.util`, `java.io`, `java.net`, `groovy.lang` or `groovy.util`, or of `java.math.BigDecimal` or `BigInteger`, which Groovy imports by default; not an aliased or static import, not in a file with another star import or a class of that name (either can be what the import is there to beat), and not in `*.gradle` files, where Gradle's own default imports (`org.gradle.api.tasks.Optional`) can need it |
| ImportFromSamePackage | on | an import of a class (or `.*`) from the file's own package. Fixable |

### Likely bugs

Rules marked off found, on real code, almost only things written that way on purpose (mostly in tests), or found nothing to measure them on. Turn them on where that doesn't apply.

| Rule | Default | Flags |
|---|---|---|
| DeadCode | on | a statement after `return`, `throw`, `break` or `continue` in the same block, on a later line; not a method or class declaration (a script's come after its `return`), a labeled statement, or a `break` right after a `return` or `throw` (the switch-case habit, kept on purpose so that removing the `return` can't let the case fall through); a second `break` right after a `break` serves no such purpose and is reported |
| EqualsAndHashCode | on | a class defining `equals(Object)` without `hashCode()`; not one with a superclass (which may define it), an annotation that generates it (`@EqualsAndHashCode`, `@Canonical`, `@Immutable`), an abstract class whose `equals(Object)` calls one of its abstract methods (the subclasses define equality, so `hashCode` belongs with them), or an `equals` that is never broader than identity (its body is just `false`, or `this.is(o)` and `o == null` tests joined by `\|\|`), which the inherited `hashCode()` already satisfies |
| EqualsOverloaded | on | an `equals` method with one parameter typed other than `Object`, which overloads `equals` instead of overriding it; not when the class, or a superclass declared in the same file, also declares `equals(Object)` (which can delegate to the overload), and not an abstract declaration |
| ObjectOverrideMisspelledMethodName | on | `equal(Object)`, `hashcode()`, `toSTring()` and other case misspellings of `equals`, `hashCode` and `toString` |
| ReturnFromFinallyBlock | on | a `return` in a `finally` block (not in a closure inside it) |
| EmptySwitchStatement | on | a `switch` with no cases |
| EmptyStaticInitializer | on | an empty `static { }` |
| EmptyInstanceInitializer | on | an empty `{ }` instance initializer |
| BrokenNullCheck | on | `x != null \|\| x.a` and `x == null && x.a`, which dereference `x` exactly when it is null |
| RemoveAllOnSelf | on | `c.removeAll(c)` instead of `c.clear()` |
| MissingNewInThrowStatement | on | `throw SomeException(...)` or `throw SomeException` without `new` (a capitalized name ending in `Exception`, `Failure` or `Fault`) |
| ExceptionNotThrown | on | a `catch` block ending in `new SomeException(...)` that is neither thrown nor the method's or closure's return value |
| UnnecessaryInstanceOfCheck | on | `!x instanceof T`, which tests the boolean `!x` (`!` binds tighter), so it is always false, or always true for `Boolean`; `!(x instanceof T)` was meant |
| NegatedInCheck | on | `!x in xs` (or `!x !in xs`), which Groovy 2.4, 3 and 4 read as `(!x) in xs`, asking whether a boolean is in `xs`; `!(x in xs)` was meant. Not `!(x in xs)`, `(!x) in xs` or `x !in xs`. On the trial repos it found only real mistakes |
| UnintendedRegexPattern | on | `s.split('.')`, `s.split('\|')`, `s.replaceAll('.', r)` or `s.replaceFirst('\|', r)` with a quoted `.` or `\|`: these methods read a regular expression, where `.` matches any character and `\|` the empty string, so `'a.b'.split('.')` is empty. Not a slashy string, a `split` on `Pattern.compile(...)` or Guava's `Splitter.on(...)` (which take the text), a replacement that isn't a plain string (a closure, a variable), or `replaceAll('.', c)` with one character `c` other than a separator (` `, `=`, `*`, `X`), which builds a run as long as the text on purpose. A separator, one of `_ - / : , ; \|`, still counts: `replaceAll('.', '-')` is far more often a dot meant to become a dash than a Markdown underline |
| ContradictoryComparison | on | `x != a \|\| x != b` (always true) or `x == a && x == b` (never true) for two different constants (strings, integers, booleans, null) and the same name or property chain `x`, anywhere in one chain of `\|\|` or `&&`. Not decimals (`1 == 1.0` in Groovy), a subject with a call in it, or a chain that assigns or increments something |
| ImpossibleSizeCheck | on | `x.size() >= 0` (always true) or `x.size() < 0` (never true), also `length()` and 0 on the left, in the condition of an `if`, `while`, `do ... while`, `for`, ternary or elvis, through `!`, `&&` and `\|\|`. Not where it changes nothing (an always true part of `&&`, a never true one of `\|\|`, counting each `!`), and not in an assertion or a Spock condition: on the corpus, 45 of 46 there were tests checking on purpose only that a call returns |
| CaseConvertedComparison | on | `s.toLowerCase() == 'Text'` with an uppercase ASCII letter in the string, or `s.toUpperCase()` with a lowercase one, by `==`, `!=` or `equals`: always false (or true for `!=`) |
| StringFormatArguments | on | `String.format` with a literal pattern whose conversions (not `%%` or `%n`) and arguments don't match in number: too few throw MissingFormatArgumentException, too many are never printed. Not a pattern that numbers its arguments (`%1$s`, `%<s`), a spread argument, or one argument for several conversions (it may be an array) |
| ModifiedWhileIterating | on | `for (x in xs)`, `xs.each { }`, `eachWithIndex` or `forEach` whose body adds to, removes from or clears `xs` (or `xs << y`): the next step throws ConcurrentModificationException. Changes inside closures of methods that run them at once (`collect`, `find`, `with`...) count; a closure that may run later doesn't. Not when a later statement of the block, or of one around it, ends the walk first (`throw`; in a for-in, `return` or a `break` of this loop, not of an inner one; in `each`, `return` only ends that call), a nested walk over `xs` (it reports itself), a body declaring its own `xs`, or a line of the file naming `xs` with `Concurrent`, `CopyOnWrite` or `synchronized`. Not in a file that names Jenkins' `ExtensionList`, `DescribableList`, `AgentProtocol` or `AbstractFolder`, whose lists can be changed during the walk, nor a property that is such a list, as `folder.healthMetrics`, `folder.properties` or `job.buildersList`. `remove()` without an argument isn't reported: on an Iterator it is the way to do this |
| DuplicateCondition | on | an `else if` whose condition is the same code as an earlier one in the same chain (comments and layout aside), so its branch never runs. Not a condition that may answer differently each time: an assignment, `++`/`--`, or a call named `next...`, `poll...`, `read...`, `pop...`, `take...`, `remove...`, `random...`; nor one after such a condition, which may have changed what it tests |
| ThrowExceptionFromFinallyBlock | off | a `throw` in a `finally` block, unless a `catch` inside the `finally` may handle it (rethrowing a saved exception after cleanup is a common idiom) |
| AssertWithinFinallyBlock | off | an `assert` in a `finally` block (tests check state after cleanup this way) |
| ToStringReturnsNull | off | a `toString()` that returns `null`, ends with `null`, or is empty (found only test fixtures doing it on purpose) |
| DuplicateSetValue | off | `[...] as Set` (or any type ending in `Set`) with the same constant twice (tests do it to check that a set drops them) |
| ConstantTernaryExpression | off | a ternary or elvis whose condition is a literal, `Boolean.TRUE` / `FALSE`, or a list or map literal |
| ConstantAssertExpression | off | an `assert` whose condition is a constant (`assert false` marks unreachable code in tests) |
| ComparisonOfTwoConstants | off | `==`, `!=`, `<`, `<=`, `>`, `>=`, `<=>`, `equals` or `compareTo` between two constants, or lists and maps of them (tests and `expect: 1 == 1` placeholders) |
| BrokenOddnessCheck | off | `x % 2 == 1`, false for negative odd numbers (nearly every real case is a count that is never negative); not of a `size()`, `length()` or `length` |
| BigDecimalInstantiation | off | `new BigDecimal(1.1)` or `new java.math.BigDecimal(1.1d)`: a BigDecimal made from a decimal or double literal, which goes through an inexact double; not `1.1f` or a whole number, as in CodeNarc (found only in tests of BigDecimal itself, with values a double holds exactly) |
| BitwiseOperatorInConditional | off | `\|` or `&` in the condition of an `if`, `while`, ternary or elvis, as the whole condition or a side of its `&&` and `\|\|`; not one that tests bits, `(flags & MASK) != 0` or `flags & 0x01`, which CodeNarc reports too (`if (flags & MASK)` is reported, and is mostly meant) |
| EmptySynchronizedStatement | off | a `synchronized` block with nothing in it; a comment counts as content, as for the other empty blocks (the projects below gave nothing to measure it on) |
| IntegerGetInteger | off | `Integer.getInteger(name)` or `Integer.getInteger(name, default)`, which reads a system property rather than parsing `name` (found mostly deliberate reads of system properties) |
| RandomDoubleCoercedToZero | off | `Math.random()` cast to `int`, `Integer`, `long` or `Long`, the initial value of a field of one of those types, or returned (directly or from a ternary or elvis branch) from a method declared to return one; not a local variable, as in CodeNarc, nor a `return` inside a closure in the method (nothing to measure it on) |
| StringLeftShiftDiscarded | on | `s << x` as a statement on a local String: Groovy's `String.leftShift` returns a new StringBuffer and leaves `s` unchanged, so whatever it meant to collect is lost (checked with Groovy 4.0.24). Only for a local declared `String` or with a plain string literal (`def s = ''`) and never assigned anything but a plain string literal, and only where the statement's value goes nowhere: not the last statement of a closure (but one passed to `each`, `eachWithIndex`, `reverseEach`, `forEach` or `times`) of a method that isn't `void`, or a script's last statement. The message offers a StringBuilder or `s += x` without naming either as the fix: both change what later code reading `s` gets |
| VoidMethodReturnsValue | on | a `return` with a value in a `void` method, a constructor or a static initializer, which Groovy doesn't compile (2.4 to 5: "Cannot use return statement with an expression on a method that returns void"). `return null` compiles and isn't reported, nor is a `return` in a closure in the method. Jenkins rewrites the methods of a pipeline before Groovy checks them, so there it works: in a Jenkinsfile, in `vars/*.groovy`, in a class of a shared library, in a file with `pipeline`, `node`, `library` or `@Library` at its top level and in a script that ends with `return this`, as those for the step `load` do, only a method with `@NonCPS` is reported. A class of a shared library is a file under a `src` directory with a `vars` directory beside it that has a `.groovy` file |
| UnescapedDollar | on | a `$` in a double-quoted string with neither a name nor `{` after it (`"echo $(date)"`), which Groovy 2.4 to 5 don't compile; reported once for each string |
| LocalVariableCalled | on | a call by the name of a local variable that holds no closure: `keyAlias keyAlias` or `keyAlias(x)` after `def keyAlias = System.getenv('KEY_ALIAS')`. Groovy calls `call` on the variable's value, which fails with `No signature of method: java.lang.String.call()`. Reported when the variable holds a string, number, boolean, list or map, or is the only argument itself |
| UnnecessaryModOne | off | `x % 1`, always 0, where `x` is a `size()` or `length()`, a whole number or a cast to one; of anything else it may be the part of a decimal after the point, which CodeNarc reports too |

### Unused code

| Rule | Default | Flags |
|---|---|---|
| UnusedPrivateField | on | a private field whose name appears nowhere else in the file, nor in another file of the project ([below](#private-members-used-from-other-files)); not `serialVersionUID`, an annotated field (`@Delegate`, `@Autowired`; `@SuppressWarnings` and `@Deprecated` don't count), a field of a class whose annotation reads fields (`includeFields`, `@Entity`, `@Builder`), or one whose type's name ends in `Extension` in a class with JUnit 5's `@ExtendWith`, as the extension there can look for such fields |
| UnusedPrivateMethod | on | a private method whose name appears nowhere else in the file (for `getX`, `isX` and `setX`, nor the property `x`), nor in another file of the project ([below](#private-members-used-from-other-files)); not an annotated method, or one called by name: `methodMissing`, `readObject` and the like, Spock's `setup` / `cleanup` / `setupSpec` / `cleanupSpec`, GPars' `afterStart` / `afterStop` / `onException` / `onInterrupt` / `onTimeout` |
| UnusedVariable | on | a local variable whose name doesn't appear after its declaration in its block, closure or switch; its own value is part of the declaration, so in `def x = env.x` the second `x` is no use of it, and neither is a property, method or key of that name (`a.x`, `a.x()`, `f(x: 1)`), while the word `x` in a string is one; not a script's top-level variable, `_`, `ignore` or `ignored`, Spock's `IOException e = thrown()` (there for its type), an annotated one (`@Field`), the model of a template (`modelTypes = { String title }`), an entry of a Jenkins pipeline's `environment { }` (`def KEY = 'v'`, which Jenkins reads as `KEY = 'v'`), or a part of `def (a, b) = ...`. Assigning it counts as a use. Fixable, when its value does nothing or is a call ([fixing](#fixing)) |

#### What counts as a use

A name counts as used wherever it appears outside comments, as a name or as a word in any string (`"$x"`, `getProperty('x')`, `@MethodSource('x')`). That can miss an unused one whose name is used elsewhere for something else, and it never reports a used one.

- A member reached through a computed name (`this."groupBy_${kind}"` or `"parse_$kind"()`) counts as used when its name starts with the literal part.
- `getProperty(name)`, `invokeMethod(name, args)` or `this[name]` with a computed name count as a use of every private member, as does any mention of `metaClass`.
- A declaration that ends a closure, or a method that returns a value, isn't reported: its value is what is returned.
- A declaration the grammar misreads, `final ClassNode name` without a value (read as a variable named `ClassNode`), is left alone.

#### Private members used from other files

Groovy doesn't enforce `private`. Another class can call a private method (`it.generateMethods()`, a `@Mixin` class's method called bare) or read a private field (`Constants.DEFAULT_PORT`).

So before UnusedPrivateField or UnusedPrivateMethod reports a member, the other Groovy files of its project are searched for its name in these forms:

- after `.`, `?.`, `*.`, `.&`, `.@` or `::` (also in a GString)
- as a whole string (`containsKey('name')`)
- for a method, called without a receiver (`name(` or `name {`)

Only a file that names the member's class counts (or its bean name, `fooService` for `FooService`). A file that declares a class of that name itself (a copy in another module) doesn't count.

A method at the top level of a `.gradle` script is also a method of its project, which another build script can call as `rootProject.f()`, `project(':a').f()`, `parent.f()`, or bare from a subproject. So it counts as used when any other `.gradle` script of the project has its name anywhere outside comments and prose strings.

Hubitat makes one script of an app or driver and each library it names in an `#include`. So in a file with an `#include` or a `library(name: .., namespace: ..)`, a top-level member counts as used when any other file of the project has its name so, and outside a project it is not reported.

The project is the nearest directory at or above the file holding `.git` or a config file, whatever files are named on the command line; with neither, the nearest holding `settings.gradle` or `settings.gradle.kts`. So `--lint .`, `--lint src/A.groovy`, pre-commit, `--changed-since` and the LSP give the same answer.

- Its files are found as a directory walk finds them. Skipped and `exclude`d directories are left out and symlinks are not followed.
- They are read once per run, and only when some file has a report of these two rules. The LSP reads them again after a save.
- If the project has more than 20,000 Groovy files, more than 256 MiB of them, or one over 10 MiB, these two rules report nothing in it.

Matching by name means an unused member can be missed when another file of the project uses the same name for something else.

A private member used only by a DSL script evaluated with the class as its delegate (a `DelegatingScript`, a builder) is reported, since nothing in Groovy code names it: the script calls it bare. Removing it breaks the script, so mark it `@SuppressWarnings('UnusedPrivateMethod')` or `@SuppressWarnings('UnusedPrivateField')`, or put that on the class to cover all its members. `--explain` says the same.

### Exceptions

| Rule | Default | Flags |
|---|---|---|
| CatchArrayIndexOutOfBoundsException | off | a `catch` of `ArrayIndexOutOfBoundsException` |
| CatchError | off | a `catch` of `Error` |
| CatchException | off | a `catch` of `Exception` |
| CatchIllegalMonitorStateException | off | a `catch` of `IllegalMonitorStateException` |
| CatchIndexOutOfBoundsException | off | a `catch` of `IndexOutOfBoundsException` |
| CatchNullPointerException | off | a `catch` of `NullPointerException` |
| CatchRuntimeException | off | a `catch` of `RuntimeException` |
| CatchThrowable | off | a `catch` of `Throwable` |
| ThrowError | off | `throw new Error(...)` |
| ThrowException | off | `throw new Exception(...)` |
| ThrowNullPointerException | off | `throw new NullPointerException(...)` |
| ThrowRuntimeException | off | `throw new RuntimeException(...)` |
| ThrowThrowable | off | `throw new Throwable(...)` |
| ConfusingClassNamedException | off | a class named `...Exception` that extends nothing, or a class not named so |
| ExceptionExtendsError | off | a class that extends `Error` |
| ExceptionExtendsThrowable | off | a class that extends `Throwable` directly |
| ReturnNullFromCatchBlock | off | a `catch` that ends in `return null` |

The Catch rules report each type of a multi-catch. Unlike CodeNarc, ReturnNullFromCatchBlock doesn't report a `return` without a value.

### Concurrency

| Rule | Default | Flags |
|---|---|---|
| BusyWait | off | a `while` or `for (;;)` loop that only sleeps |
| DoubleCheckedLocking | on | `if (x == null) { synchronized (lock) { if (x == null) { x = ... } } }` on a field that isn't `volatile` |
| InconsistentPropertyLocking | on | a getter with `@WithReadLock` or `@WithWriteLock` whose setter has neither and only sets the field, or the other way round; not on a `volatile` field |
| InconsistentPropertySynchronization | on | a `synchronized` (or `@Synchronized`) getter whose setter isn't and only sets the field, or the other way round, the ones Groovy generates for a property included; not on a `volatile` field |
| NestedSynchronization | off | a `synchronized` block inside another |
| NoScriptBindings | off | an assignment to a name that a script declares nowhere, which makes it a variable of the script's binding: not a local variable, a parameter or a `@Field`, and not in a class, a Gradle script or the `environment` of a pipeline |
| StaticCalendarField | off | a static `Calendar` field, or one set from `Calendar.getInstance()` |
| StaticConnection | off | a static `java.sql.Connection` field |
| StaticDateFormatField | on | a static field set from `DateFormat.getDateInstance()` and the like, or a `DateFormat` one set from `new SimpleDateFormat(...)`, outside test files, and not where the file takes a lock around it or has a `main` method |
| StaticMatcherField | off | a static `Matcher` field |
| StaticSimpleDateFormatField | on | a static `SimpleDateFormat` field, or one set from `new SimpleDateFormat(...)` (StaticDateFormatField reports one declared as `DateFormat`), outside test files, and not where the file takes a lock around it or has a `main` method |
| SynchronizedMethod | off | a `synchronized` method |
| SynchronizedOnBoxedPrimitive | on | `synchronized` on a field of a boxed type (`Integer`, `Boolean`, ...) |
| SynchronizedOnGetClass | off | `synchronized (getClass())` |
| SynchronizedOnReentrantLock | on | `synchronized` on a `ReentrantLock` field that the file also calls `lock()` or the like on |
| SynchronizedOnString | on | `synchronized` on a field set to a string literal |
| SynchronizedOnThis | off | `synchronized (this)` |
| SynchronizedReadObjectMethod | off | a private `readObject(ObjectInputStream)` of a Serializable class that is `synchronized`, or whose whole body is |
| ThisReferenceEscapesConstructor | off | a constructor that passes `this` to a call |
| ThreadGroup | off | `new ThreadGroup(...)`, or a call to `getThreadGroup()` |
| ThreadLocalNotStaticFinal | off | a `ThreadLocal` field that isn't both `static` and `final` |
| ThreadYield | off | `Thread.yield()` |
| UseOfNotifyMethod | off | `notify()` |
| VolatileArrayField | off | a `volatile` array field |
| WaitOutsideOfWhileLoop | on | `if (...) wait()` in a `synchronized` block or method: not in a loop, nor in a closure or a method the file calls, which may be called from one |

Where these differ from CodeNarc on purpose:

- NoScriptBindings leaves alone what CodeNarc reports and is no variable of the script's binding: a parameter of a method or closure, a script's `@Field`, the variables of `for (a in b)`, `try (...)` and `catch`, the variables in the `environment { }` of a pipeline, and Gradle scripts, where `version = '1.0'` sets a property of the project.
- A field set from `new SimpleDateFormat(...)` and declared as `DateFormat` gets one report, from StaticDateFormatField, not two.
- DoubleCheckedLocking leaves a `volatile` field alone.
- The InconsistentProperty rules also look at a private field with its own getter and setter, and report only a pair of which both are there.

### Security

| Rule | Default | Flags |
|---|---|---|
| FileCreateTempFile | off | `File.createTempFile(...)`, outside test files |
| GrailsMassAssignment | off | a Grails object filled from a request: `new Book(params)` or `book.properties = params` |
| InsecureRandom | off | `new Random()` or `Math.random()`, outside test files |
| NonFinalPublicField | off | a field declared `public` and not `final` |
| ObjectFinalize | off | a call to `finalize()` (not `super.finalize()`) |
| PublicFinalizeMethod | off | a `finalize()` method that isn't `protected` |
| SystemExit | off | `System.exit(...)` |
| UnsafeArrayDeclaration | off | a `public static final` array field |

InsecureRandom and FileCreateTempFile skip test files, as CodeNarc does. GrailsMassAssignment leaves `super(params)` alone, and a copy of the map, `new LinkedHashMap(params)`.

### Serialization

| Rule | Default | Flags |
|---|---|---|
| EnumCustomSerializationIgnored | on | an enum that declares `serialVersionUID`, `serialPersistentFields`, a private `writeObject` or `writeReplace` |
| SerialPersistentFields | on | a `serialPersistentFields` of a Serializable class that isn't `static` and `final`, isn't private or has another type than `ObjectStreamField[]`, or a misspelled one |
| SerialVersionUID | on | a `serialVersionUID` that isn't `static` and `final`, or not of a whole number type, in a class that implements or extends something |
| SerializableClassMustDefineSerialVersionUID | off | a class that implements `Serializable` and has no `serialVersionUID` |

SerialVersionUID doesn't ask for `private`, which the JVM doesn't need. A class that imports another `Serializable` isn't taken for a `java.io.Serializable`.

### Logging

| Rule | Default | Flags |
|---|---|---|
| LoggerForDifferentClass | off | a logger made for another class than the one it is in, or one around it (`LoggerFactory.getLogger(Other)`) |
| LoggerWithWrongModifiers | off | a logger that isn't `private static final` |
| LoggingSwallowsStacktrace | off | `log.error(x)` with one argument in a `catch` that doesn't throw, where `log` is a logger the class declares |
| MultipleLoggers | off | a class with more than one logger |
| PrintStackTrace | off | `e.printStackTrace()` or `StackTraceUtils.printSanitizedStackTrace(e)` |

Unlike CodeNarc, LoggerForDifferentClass accepts the class around a nested one, and LoggingSwallowsStacktrace leaves a `catch` that throws alone.

### Declarations

| Rule | Default | Flags |
|---|---|---|
| AssignmentToStaticFieldFromInstanceMethod | off | an instance method that assigns a static field of its class |
| BooleanMethodReturnsNull | off | `return null` in a method declared `boolean` or `Boolean`, or in a method or closure that otherwise returns only `true` and `false` |
| BuilderMethodWithSideEffects | off | a `void` method named `create...`, `make...` or `build...` |
| ClassNameSameAsSuperclass | off | a class with the simple name of the class it extends |
| CloneableWithoutClone | off | a class that implements `Cloneable` and has neither a `clone()` method nor `@AutoClone` |
| CompareToWithoutComparable | off | a class with an `int compareTo(x)` that extends and implements nothing |
| ConfusingMethodName | off | a method whose name differs from another's with the same parameter types only in case, or from a field's at most in case |
| EmptyClass | off | a class with nothing in it, not even a comment, that extends and implements nothing and has no annotation |
| EmptyMethod | off | a method with an empty body, not even a comment, without `@Override` or `@Pointcut` and not in an abstract class |
| GroovyLangImmutable | on | `@groovy.lang.Immutable`, by its full name or an import |
| InterfaceNameSameAsSuperInterface | off | an interface with the simple name of one it extends |
| ReturnsNullInsteadOfEmptyArray | off | `return null` in a method declared to return an array, or that elsewhere returns a value cast to one |
| ReturnsNullInsteadOfEmptyCollection | off | `return null` in a method declared to return a collection or map, or in a method or closure that elsewhere returns a new one |
| UnusedMethodParameter | off | a parameter of a method or constructor that isn't private whose name appears nowhere in it (not one named `ignored` or `_`, `main`'s, or with `@Override`) |
| UnusedPrivateMethodParameter | off | a parameter of a private method or constructor whose name appears nowhere in it (not one named `ignored` or `_`) |

Where these differ from CodeNarc on purpose:

- EmptyClass and EmptyMethod leave a body with a comment alone, and EmptyClass a class that extends or implements something.
- CompareToWithoutComparable leaves a class with a parent or interface alone, which may be the `Comparable`.
- BuilderMethodWithSideEffects leaves a method with a quoted name alone, such as a Spock feature.
- The rules on `return null` don't count a `return` without a value, nor `x ?: null`.
- UnusedMethodParameter leaves the methods of an anonymous class alone, which override others.
- For the parameter rules the name anywhere in the method is a use, in a string or an annotation too.

### Calls and literals

| Rule | Default | Flags |
|---|---|---|
| BooleanGetBoolean | off | `Boolean.getBoolean(x)` |
| ClassForName | off | `Class.forName(...)` |
| CollectAllIsDeprecated | off | `xs.collectAll { }`, in a file with no `collectAll` of its own |
| ConfusingMultipleReturns | off | `def a, b = 1`, which sets only `b`; not with a type, `int i, n = 0` |
| DateFormatWeekYear | on | `YYYY` in a date pattern with a month and a day, or in one for `SimpleDateFormat`, `ofPattern` or `format`, and no week in it. Not where the file uses Joda-Time. Not a CodeNarc rule |
| ExplicitGarbageCollection | off | `System.gc()`, `System.runFinalization()` or `Runtime.runtime.gc()` |
| GStringAsMapKey | off | a map key with something interpolated (`["$name": 1]`) |
| GStringExpressionWithinString | off | `${...}` in a string in single quotes, not in an annotation |
| HardCodedWindowsFileSeparator | off | `new File(...)` with a backslash in the path |
| HardCodedWindowsRootDirectory | off | `new File(...)` with a path on a drive (`C:\...`) |
| HashtableIsObsolete | off | the class `Hashtable` |
| ImportFromSunPackages | off | an import from `sun.*` |
| LocaleSetDefault | off | `Locale.setDefault(...)` or `Locale.default = ...` |
| LongLiteralWithLowerCaseL | off | a long literal that ends in `l` (`10l`). Fixable |
| MultipleUnaryOperators | off | two of `!`, `~`, `-` and `+` in a row (not `!!`, which DoubleNegative reports, nor `~-x` and `-~x`) |
| ParameterAssignmentInFilterClosure | on | `=` on the parameter, or a property of it, as the answer of the closure of `find`, `findAll`, `any`, `every`, `grep` and the like: its last statement, or in a `return` |
| SimpleDateFormatMissingLocale | off | `new SimpleDateFormat(...)` without a locale |
| UnnecessaryBooleanExpression | off | `&&` or `\|\|` with a constant (`x \|\| true`), or `!` before one |
| UnnecessaryCollectionCall | on | `xs.containsAll(xs)` or `xs.retainAll(xs)`, outside test files |
| UnnecessarySelfAssignment | off | `x = x` or `a.b = a.b`. Partly fixable: `f(x = x)` |
| UnusedArray | on | a new array of a fixed size, or of values that call nothing, as a statement that isn't the last of its block |
| UnusedObject | off | `new X(...)` as a statement, not the last of its block, outside test files |
| VectorIsObsolete | off | the class `Vector` |

Where these differ from CodeNarc on purpose:

- UnnecessaryBooleanExpression leaves a row of a Spock data table (`1 || 2`) alone, and `!null` or `!null as Type` as an argument, which a Spock interaction uses.
- ParameterAssignmentInFilterClosure leaves `filter { }` alone, which in Gradle sets up a test filter, and sees an assignment to an attribute (`it.@name = 'x'`).
- UnnecessarySelfAssignment leaves `def x = x` alone, which copies a field or a script variable, and `state.x = state.x`, which saves a change inside `x` on Hubitat and SmartThings.
- UnusedObject and UnusedArray leave the last statement of a block alone, which may be its value, and the body without braces of an `if` or a loop. UnusedObject also leaves `new Node(parent, 'name')` alone, as a `Node` adds itself to its parent, and a statement of a `try` with a `catch`, which finds out whether the arguments are valid.
- GStringExpressionWithinString leaves `"\${x}"` alone, where the escape shows that it is meant.
- LongLiteralWithLowerCaseL sees a literal anywhere, not only at the end of a line.

### Names

| Rule | Default | Flags |
|---|---|---|
| AbstractClassName | off | an abstract class whose name doesn't match the `regex` option; without one the rule does nothing |
| ClassName | off | a class, interface, trait, enum, record or annotation whose name doesn't start with a capital letter, or has something other than letters, digits and `_` in it |
| FieldName | off | a field (with `private`, `protected` or `public`, in an interface, or an enum's constant) not named like `orderCount`, or like `MAX_COUNT` when it is `static final` |
| InterfaceName | off | an interface or annotation whose name doesn't match the `regex` option; without one the rule does nothing |
| MethodName | off | a method whose name doesn't start with a small letter, or has something other than letters, digits and `_` in it |
| PackageName | off | a package name with anything but small letters, digits and dots in it |
| PackageNameMatchesFilePath | off | a package that isn't the directory the file is in, from the project's `groupId` on; without that option the rule does nothing |
| ParameterName | off | a parameter of a method, constructor, closure or lambda not named like `orderCount` |
| PropertyName | off | a property (a field without `private`, `protected` or `public`) not named like `orderCount`, or like `MAX_COUNT` when it is `static final` |
| VariableName | off | a local variable not named like `orderCount` (not a script's `@Field`) |

Each compares whole names with a regular expression, one of its [options](#options). A type in another is `Outer$Inner` to ClassName, AbstractClassName and InterfaceName, as in CodeNarc, so a pattern of your own has to allow for the `$`.

Where these differ from CodeNarc on purpose:

- PackageName reports a file once, not once for each class in it.
- PackageNameMatchesFilePath takes `groupId` as plain text, not as a regular expression, and looks for the package at the end of the path, so that a directory above the project may have the group's name too.
- FieldName tells a field from a property by its modifiers alone. CodeNarc leaves out a field with the name of a property in any class of the file.

### Sizes and complexity

| Rule | Default | Flags |
|---|---|---|
| AbcMetric | off | a method, or the average of a class's methods, with an ABC score over 60: assignments, branches (calls and property reads) and conditions, put together as the length of a vector |
| ClassSize | off | a class with more than 1000 lines |
| CyclomaticComplexity | off | a method, or the average of a class's methods, with a cyclomatic complexity over 20: one, and one more for each `if`, loop, `case`, `catch`, `&&`, `\|\|`, `?:` and `?.` |
| LineLength | off | a line with more than 120 characters, or more than `max_line_length` where that is set, other than an `import` or `package` |
| MethodCount | off | a class or script with more than 30 methods |
| MethodSize | off | a method or constructor with more than 100 lines |
| NestedBlockDepth | off | a block, loop, `case`, `catch` or closure in more than 5 others |
| ParameterCount | off | a method or constructor with more than 5 parameters, other than one with `@Override` |

The limits are the rules' [options](#options). When `--lint --fix` checks that a fix brings no new violation, it leaves out these rules, those on [what a project rules out](#what-a-project-rules-out) and those on layout.

With `max_line_length` in the config, LineLength reports what [line wrapping](formatting.md#line-wrapping) leaves too long, and counts a tab as `indent` columns, as wrapping does. With a `length` of its own a tab is one character, as in CodeNarc.

AbcMetric and CyclomaticComplexity count what GMetrics does, which CodeNarc uses. A closure counts with the method, field or script it is in. In the average of a class, a closure that is a field's value counts as a method. NestedBlockDepth counts as CodeNarc does: a `do` loop, `default:` and a plain block add no depth, and calls on a builder are left out with all that is in them (`ignoreRegex`).

Where these differ from CodeNarc on purpose:

- AbcMetric and CyclomaticComplexity count the value before `?:` once, CodeNarc twice. They don't count what is in an annotation. In a `try` with resources and in a `switch` with a value they count the code as written, CodeNarc the code Groovy makes of it.
- MethodCount doesn't count the methods Groovy adds to an enum or a script.
- NestedBlockDepth reports a `catch` of several types once, CodeNarc once for each type.

CrapMetric, which needs a test coverage report, is not there.

### What a project rules out

These do nothing until an option says what to look for.

| Rule | Default | Flags |
|---|---|---|
| IllegalClassMember | off | a field, property or method with modifiers that the options rule out, in the classes or files they name; without both the rule does nothing |
| IllegalClassReference | off | a class that the `classNames` option lists, by the name the code has for it |
| IllegalPackageReference | off | an import from, or a class written with, a package that the `packageNames` option lists |
| IllegalRegex | off | code that the regular expression in the `regex` option matches, once for each line that a match starts in |
| IllegalString | off | a file with the text in the `string` option in it, reported where it is first |
| IllegalSubclass | off | a class that extends one that the `superclassNames` option lists |
| RequiredRegex | off | a file without a match for the regular expression in the `regex` option |
| RequiredString | off | a file without the text in the `string` option |

```toml
[lint]
IllegalPackageReference = { packageNames = "org.example.internal", doNotApplyToFilesMatching = '.*/internal/.*' }
IllegalClassMember = { applyToClassNames = "*Service", allowedFieldModifiers = "static final" }
RequiredRegex = { regex = 'Copyright \d{4}', violationMessage = "no license header" }
```

groovyfmt doesn't resolve names: `Mailer` and `org.example.Mailer` are different names to IllegalClassReference and IllegalSubclass, as in CodeNarc. `*.Mailer,Mailer` takes both.

So that a config can't hold up a run or fill the memory, all regular expressions of the configs a run uses may take 8 MB of memory together, once compiled. Equal ones count once. The largest in public configurations take less than 26 KB. A config that goes over that is an error, which names it and the option. A run that only formats or parses compiles none, so `--check` doesn't tell of it, nor of all that can be wrong with a regular expression.

For one file there are two limits more:

- The patterns and lists of names in all options together get 600 million steps, which can take several seconds: 3 for the slowest pattern measured on an idle build machine, 6 for one on a busy server. For each character it reads, a pattern takes about as many steps as it has parts: `TODO` 12, `[a-z]{200}` over 200. It reads the file once. One that can match a line break (`\s`, `[^x]`, `(?s)`) then counts for each match what it may have read past where the match starts: no further than the longest match the file has room for, or to its end where the pattern is too complex to tell.
- All settings of these rules and of those on sizes together make at most 100,000 reports.

A pattern as short as `\s*//\s*TODO` can read a file of 10 MB, the largest there is. Many long patterns on a file of several MB can reach the limit. `--lint --fix` reads a file with these patterns when it lints it and again when it lints the fixed text, not for each fix it tries. A fix doesn't depend on them, but for the `applyTo` and `doNotApplyTo` options of its own rule. All tries together get 600 million steps for those, and where that is not enough the code is left alone. What wasn't looked for is itself reported, whatever the options say of the rule's reports: `not looked for <pattern> from here on: the patterns for this file take too much work`.

Where these differ from CodeNarc on purpose:

- IllegalRegex makes one report for a line with several matches, and goes on after it in the next line. CodeNarc reports the line again for each.
- An import is one report, not two.
- IllegalClassReference and IllegalPackageReference also see the type of a `catch` or `throws`, a type argument (`List<Mailer>`) and an annotation.
- IllegalClassMember leaves out the constants of an enum.

### Unnecessary code

| Rule | Default | Flags |
|---|---|---|
| UnnecessaryCatchBlock | off | a `catch` that only throws what it caught, when every `catch` of the `try` does. Fixable |
| UnnecessaryConstructor | off | the only constructor of a class when it takes nothing and does nothing, or only calls `super()`; not a private or protected one, nor in a class whose annotations write constructors (`@TupleConstructor`, `@Canonical` and the like). Fixable |
| UnnecessaryDefInFieldDeclaration | off | `def` on a field that has a type, or is `private`, `protected`, `public`, `static`, `final` or `strictfp`. Fixable |
| UnnecessaryDefInMethodDeclaration | off | `def` on a constructor, or on a method that has a return type or a modifier such as `private` or `static`; not on one with type parameters. Fixable |
| UnnecessaryDefInVariableDeclaration | off | `def` on a variable that has a type, or is `final` or the like. Fixable |
| UnnecessaryElseStatement | off | an `else` when each branch before it always returns |
| UnnecessaryFinalOnPrivateMethod | off | a method that is both `private` and `final`. Fixable |
| UnnecessaryIfStatement | off | an `if` that only answers `true` or `false`, or a branch that is only a constant and isn't the last statement of its block. Fixable |
| UnnecessaryNullCheck | off | a condition `x != null && x.y`, which is `x?.y`; `x.y && x != null`, where `x.y` has already failed for null; and `this` or `super` compared with null. Fixable |
| UnnecessaryNullCheckBeforeInstanceOf | off | `x != null && x instanceof T`. Fixable |
| UnnecessaryOverridingMethod | off | a method that only calls the same method of the superclass with the same arguments; not one with an annotation other than `@Override`, a `synchronized` or `final` one, or `clone` |
| UnnecessaryPublicModifier | off | `public` on a class, a method or a constructor; not on a method with type parameters, nor under `@PackageScope`. Fixable |
| UnnecessaryReturnKeyword | off | `return` before the value of the last statement of a method or closure, unless the value is a closure. Fixable |
| UnnecessaryTernaryExpression | off | `x == y ? true : false`, or `?:` with the same value on both sides. Fixable |
| UnnecessaryTransientModifier | off | a `transient` field in a class that extends and implements nothing, so it isn't Serializable; not in a class with an annotation |

Where these differ from CodeNarc on purpose:

- UnnecessaryReturnKeyword leaves a `return` without a value alone: without it, the method would return the value of the statement before.
- UnnecessaryPublicModifier leaves a class under `@PackageScope`, and its members, alone: the annotation takes the visibility of whatever isn't marked `public`.
- UnnecessaryTransientModifier leaves a class alone that extends or implements anything, which may be Serializable by way of another file, and one with an annotation.
- UnnecessaryConstructor leaves a class alone whose annotations write or read its constructors, and a constructor with a comment in it.
- UnnecessaryOverridingMethod leaves alone a method with an annotation other than `@Override`, one that is `synchronized` or `final`, and `clone`, which is protected in Object.
- UnnecessaryIfStatement also reports `if (a == b) return true` when the last statement of the method after it is `false`, without the word `return`.
- UnnecessaryNullCheck looks at the conditions of `if`, `while`, `?:`, `!` and `assert`. Elsewhere `x != null && x.y` is `false` for a null `x`, and `x?.y` is null.

### Unnecessary calls and literals

| Rule | Default | Flags |
|---|---|---|
| UnnecessaryBigDecimalInstantiation | off | `new BigDecimal(...)` of a string constant with a `.`, or of a double constant. Fixable |
| UnnecessaryBigIntegerInstantiation | off | `new BigInteger(...)` of a string constant. Fixable |
| UnnecessaryBooleanInstantiation | off | `new Boolean(...)`, or `Boolean.valueOf` of a constant. Fixable |
| UnnecessaryCallForLastElement | off | `xs[xs.size() - 1]`, `xs.get(xs.size() - 1)` or `xs[xs.length - 1]`. Fixable |
| UnnecessaryCallToSubstring | off | `s.substring(0)` |
| UnnecessaryCast | off | a cast of a literal to the type it has (`(int) 1`, `[] as List`), or of `new X()` to `X`. Fixable |
| UnnecessaryCollectCall | off | `xs.collect { it.y }` or `xs.collect { it.f(...) }` whose closure is only that |
| UnnecessaryDotClass | off | `Foo.class`; not on a name in capitals that may be a constant, unless the file imports or declares it. Fixable |
| UnnecessaryDoubleInstantiation | off | `new Double(...)` of a string or double constant. Fixable |
| UnnecessaryFail | off | `fail()` without a message in a `catch`, in a test class |
| UnnecessaryFloatInstantiation | off | `new Float(...)` of a string or float constant. Fixable |
| UnnecessaryGetter | off | `x.getY()`, or `x.isY()`; not `getClass()`, `isEmpty()`, a call on `super`, or one in a class with a field `y`. Fixable |
| UnnecessaryInstantiationToGetClass | off | `new X().getClass()` |
| UnnecessaryIntegerInstantiation | off | `new Integer(...)` of a string or integer constant. Fixable |
| UnnecessaryLongInstantiation | off | `new Long(...)` of a string or long constant. Fixable |
| UnnecessaryObjectReferences | off | more than five statements in a row that call a method of the same variable, or set a property of it; a label (Spock's `when:`) starts a new row |
| UnnecessaryPackageReference | off | a class with its package (`java.util.Date`) when Groovy imports the package by default or the file imports the class; not in a `.gradle` file, nor where another class of the same name is imported or declared. Fixable |
| UnnecessaryParenthesesForMethodCallWithClosure | off | empty parentheses before the only argument, a closure: `xs.each() { }`. Fixable |
| UnnecessarySafeNavigationOperator | off | `?.` after a literal, `new X()`, `this` or `super`. Fixable |
| UnnecessarySetter | off | a statement `x.setY(z)`; not a call on `super`, one in a class with a field `y`, or one without a receiver in a closure or script |
| UnnecessaryStringInstantiation | off | `new String(...)` of a constant. Fixable |
| UnnecessaryToString | off | `toString()` on a string, on what is added to a string constant or interpolated in a string, or on the value of a String variable or field. Fixable |

Where these differ from CodeNarc on purpose:

- UnnecessaryDotClass leaves `FOO.class` alone, where `FOO` is probably a constant and this the class of its value, as well as a name the file declares as a variable.
- UnnecessaryGetter leaves `isEmpty()` alone: `xs.empty` on a list reads `empty` of each element. It also leaves a call on `super` alone.
- UnnecessaryObjectReferences counts calls and assignments, not comparisons such as those after `then:` in a Spock spec.
- UnnecessarySetter reports a call in a closure too, where CodeNarc doesn't look, but not one without a receiver there or in a script, which may be the delegate's.
- UnnecessaryPackageReference leaves alone a `.gradle` file, where Gradle imports classes of its own, and a class that has a namesake among the file's imports and classes, or may have one in another package imported whole.
- UnnecessaryInstantiationToGetClass leaves `new X() { }.getClass()` alone, which is the anonymous class.
- UnnecessaryObjectReferences leaves calls on a class (`Assert.f()`) alone.
- UnnecessaryCollectCall also reports a closure with a `return`.

### Simplifications

| Rule | Default | Flags |
|---|---|---|
| AddEmptyString | off | `'' + x` |
| ConfusingTernary | off | `x != y ? a : b` or `!x ? a : b`; not a comparison with null, `true` or `false`. Fixable |
| ConsecutiveLiteralAppends | off | `append('a').append('b')`, two constants one after the other on a line; not on an object of a class that isn't known to build a text, which may keep each by itself. Fixable |
| ConsecutiveStringConcatenation | off | `'a' + 'b'`, two constants on a line, at least one of them a string. Fixable |
| CouldBeElvis | off | `if (!x) { x = y }` without an `else`. Fixable |
| IfStatementCouldBeTernary | off | an `if` and its `else` that only return a constant each, a string, list or map included. Fixable |
| InvertedCondition | off | `==` with a constant on the left. Fixable |
| InvertedIfElse | off | `if (!x) { } else { }`; not an `if` after an `else`, nor one before an `else if`. Fixable |
| TernaryCouldBeElvis | off | `x ? x : y`, or `f() ? f() : y`. Fixable |

Where these differ from CodeNarc on purpose:

- IfStatementCouldBeTernary also reports an `if` before a last statement that is a constant without the word `return`.
- A chain of `+` or of `append` calls is one report for each run of constants, not one for each pair.

### Groovy's own syntax

| Rule | Default | Flags |
|---|---|---|
| ExplicitArrayListInstantiation | off | `new ArrayList()` without arguments. Fixable |
| ExplicitCallToAndMethod | off | a call `x.and(y)`; not on `this`. Fixable |
| ExplicitCallToCompareToMethod | off | a call `x.compareTo(y)` |
| ExplicitCallToDivMethod | off | a call `x.div(y)`, not of a string, a closure or named arguments. Fixable |
| ExplicitCallToEqualsMethod | off | a call `x.equals(y)`. Partly fixable: a string constant and a String variable |
| ExplicitCallToGetAtMethod | off | a call `x.getAt(y)`. Fixable |
| ExplicitCallToLeftShiftMethod | off | a call `x.leftShift(y)`. Fixable |
| ExplicitCallToMinusMethod | off | a call `x.minus(y)`. Fixable |
| ExplicitCallToModMethod | off | a call `x.mod(y)` |
| ExplicitCallToMultiplyMethod | off | a call `x.multiply(y)`. Fixable |
| ExplicitCallToOrMethod | off | a call `x.or(y)`; not on `this`. Fixable |
| ExplicitCallToPlusMethod | off | a call `x.plus(y)`. Fixable |
| ExplicitCallToPowerMethod | off | a call `x.power(y)`. Fixable |
| ExplicitCallToPutAtMethod | off | a call `x.putAt(y, z)`. Fixable |
| ExplicitCallToRightShiftMethod | off | a call `x.rightShift(y)`. Fixable |
| ExplicitCallToXorMethod | off | a call `x.xor(y)`. Fixable |
| ExplicitHashMapInstantiation | off | `new HashMap()` without arguments |
| ExplicitHashSetInstantiation | off | `new HashSet()` without arguments |
| ExplicitLinkedHashMapInstantiation | off | `new LinkedHashMap()` without arguments. Fixable |
| ExplicitLinkedListInstantiation | off | `new LinkedList()` without arguments |
| ExplicitStackInstantiation | off | `new Stack()` without arguments |
| ExplicitTreeSetInstantiation | off | `new TreeSet()` without arguments |

Where these differ from CodeNarc on purpose:

- ExplicitCallTo...Method leaves a call on a class, `Matrix.multiply(b)`, alone: a static method is no operator.
- Explicit...Instantiation leaves a class alone that the file imports from another package.

### Things to avoid

| Rule | Default | Flags |
|---|---|---|
| CloseWithoutCloseable | off | a `void close()` that isn't private, in a class that extends and implements nothing |
| ClosureInGString | off | a closure in a string, `"${-> x}"`, in a [Jenkins pipeline](#jenkinsfiles) or a shared library's step or class, or in the files that the option `applyToFileNames` names |
| Instanceof | off | `instanceof` with a type not named `...Exception` (option `ignoreTypeNames`); not in test files |
| JUnitPublicNonTestMethod | off | a public method of a class named `...Test`, `...Tests`, `...TestCase` or `...Spec` that is no test, `setUp()` or `tearDown()`, isn't static, and has none of the annotations in the option `ignoreMethodsWithAnnotations`; not in a Spock spec |
| JUnitTestMethodWithoutAssert | off | a test (`void test...()`, or `void` and marked `@Test`) of a class named `...Test`, `...Tests`, `...TestCase` or `...Spec` without `assert` or a call named as the option `assertMethodPatterns` says, there or in a method of the file that it calls; not one with `expected` or `timeout` in its `@Test`, nor a feature of a Spock spec with a condition in a `then:` or `expect:` block |
| Println | off | a call of `println`, `print` or `printf`, unless the file has a method or variable of the name |
| StatelessClass | off | a field that isn't `final`, in the classes or files that an `applyTo...` option names; without one the rule does nothing. Not in an `@Immutable` class, nor a field marked `@Inject` or `@Value` |
| SystemErrPrint | off | a call of `System.err.print`, `println` or `printf` |
| SystemOutPrint | off | a call of `System.out.print`, `println` or `printf` |

Where these differ from CodeNarc on purpose:

- ClosureInGString looks at every pipeline that groovyfmt knows as one, not only at a file named `Jenkinsfile`.
- CloseWithoutCloseable leaves a class or interface alone that extends or implements anything, which may be Closeable by way of another file.
- JUnitTestMethodWithoutAssert follows calls to other methods of the file.
- JUnitPublicNonTestMethod leaves Spock specs alone, whose feature methods are public. A spec, for this rule, JUnitTestMethodWithoutAssert and JUnitPublicProperty, extends a class named `...Spec` or `...Specification`, or any class not named `...TestCase` if one of its methods has a `then:` or `expect:` block and none is marked `@Test`. The two rules on tests look at classes named like tests, or at those that `applyToClassNames` lists.
- Println leaves a file alone that has a `println` or `print` method anywhere in it.

### Style

| Rule | Default | Flags |
|---|---|---|
| CouldBeSwitchStatement | off | three or more `if`s in a row, `else if` included, that compare the same variable or property with `==` or `instanceof` |
| FactoryMethodName | off | a method named as the option `regex` says (`build...` or `create...`) in a class not named `...Builder`, and one named `create...` in a class that is; not one with `@Override`, nor a name in quotes, such as a Spock feature |
| GetterMethodCouldBeProperty | off | a public `getX()` that only returns a number, string, boolean or `null`, a constant, or a name that starts with a capital; not in an interface, which can't have properties; the option `ignoreMethodsWithOverrideAnnotation` leaves out those with `@Override` |
| ImplementationAsType | off | a variable, field, parameter or return type declared as a collection class such as `ArrayList` or `ConcurrentHashMap`, or as `GregorianCalendar` |
| ImplicitClosureParameter | off | each use of `it` in a closure without parameters, and, unless the option `allowUsingItAsParameterName` is on, a parameter named `it` |
| JUnitPublicProperty | off | a property (a field without `public`, `protected`, `private` or an annotation) of a class named `...Test`, `...Tests`, `...TestCase` or `...Spec`, unless the option `ignorePropertyNames` has it; not in a Spock spec |
| JavaIoPackageAccess | off | `new File(...)`, `new FileOutputStream(...)`, `new FileReader(...)` or `new RandomAccessFile(...)`; not in test files |
| NestedForLoop | off | a `for` in another `for` |
| NoDouble | off | a field, variable, parameter of a method or return type declared as `double` or `Double` |
| ParameterReassignment | off | a parameter of a method or closure that is assigned to with `=` |
| PrivateFieldCouldBeFinal | off | a private field without annotations that is set either where it is declared or in a constructor of its class, and nowhere else in the file; not one that `ignoreFieldNames` has, nor, with `ignoreJpaEntities`, one of a class marked `@Entity` or `@MappedSuperclass` |
| StaticFieldsBeforeInstanceFields | off | a static field below a field of the instances |
| StaticMethodsBeforeInstanceMethods | off | a static method below an instance method that is as visible as it (public, protected or private), unless the option `ignoreMethodNames` has it |

None of these has a fix. Another file can see the change (a name, a type, the order of members that a report or a serializer lists), or the new name is for a person to choose.

Where they differ from CodeNarc on purpose:

- CouldBeSwitchStatement looks at `if`s that follow one another, not at one inside another, and reports a run of them once. A comparison with the value on the left (`1 == x`) doesn't count.
- JUnitPublicProperty leaves Spock specs alone, where `def x = ...` is the usual way to set up what a feature uses. It also leaves out a property with an annotation, which the framework may need to be public, as JUnit 4 does for `@Rule`.
- JavaIoPackageAccess leaves a class of the same name alone that the file imports from another package, and so does ImplementationAsType.
- ParameterReassignment also looks at the parameters of a constructor.
- PrivateFieldCouldBeFinal leaves out a static field that a constructor sets and a field that the constructor of another class sets, neither of which can be final. It also leaves out a field that a constructor sets again after the declaration, one that is set on another object (`copy.x = 1`) or by name (`new A(x: 1)`), a `volatile` one, and one with an annotation other than `@SuppressWarnings`, as many are for a framework that sets the field.
- StaticMethodsBeforeInstanceMethods compares the methods of one class, not those of all classes in the file. Methods with `@PackageScope` are a group of their own; CodeNarc counts them as public.

### Classes and members

| Rule | Default | Flags |
|---|---|---|
| AbstractClassWithPublicConstructor | off | a public constructor of an abstract class |
| AbstractClassWithoutAbstractMethod | off | an abstract class without an abstract method, unless it extends a class named `Abstract...` or `Base...`; with the option `enhancedMode`, nor one that extends an abstract class of the file |
| AssignCollectionSort | off | a variable declared with the result of `list.sort()`, on its own or with one more call after it; not with `false` as the first argument |
| AssignCollectionUnique | off | a variable declared with the result of `list.unique()`, on its own or with one more call after it; not with `false` as the first argument |
| CloneWithoutCloneable | off | a `clone()` in a class that isn't Cloneable, where the file declares every type it extends and implements |
| ConstantsOnlyInterface | off | an interface with fields and no methods |
| DirectConnectionManagement | off | a call of `DriverManager.getConnection(...)` |
| EmptyMethodInAbstractClass | off | a method of an abstract class that is `void` and has no code, or only returns `null`; not a private or static one |
| FinalClassWithProtectedMember | off | a protected field, method or constructor of a final class; not a method with `@Override` |
| JdbcConnectionReference | off | `java.sql.Connection` by its full name, in an import too |
| JdbcResultSetReference | off | `java.sql.ResultSet` by its full name, in an import too |
| JdbcStatementReference | off | `java.sql.Statement`, `PreparedStatement` or `CallableStatement` by its full name, in an import too |
| MissingOverrideAnnotation | off | a method without `@Override` that overrides one of a class or interface in the same file, or `toString()`, `hashCode()`, `equals(Object)`, `clone()` or `finalize()` |
| NoFloat | off | a field, variable, parameter of a method or return type declared as `float` or `Float` |
| NoJavaUtilDate | off | `new Date(...)`, `Date.parse(text)` or `Date.UTC(...)` of `java.util.Date` |
| NonFinalSubclassOfSensitiveInterface | off | a class that isn't final and extends `Permission`, `BasicPermission` or `PrivilegedActionException` or implements `PrivilegedAction`, all of `java.security`; not an abstract one |
| OptionalCollectionReturnType | off | a method that returns an `Optional` of a collection or map, such as `Optional<List<String>>` |
| OptionalField | off | a field or property declared as `Optional` |
| OptionalMethodParameter | off | a parameter of a method or constructor declared as `Optional` |
| PublicInstanceField | off | a field declared `public` that isn't static |
| PublicMethodsBeforeNonPublicMethods | off | a public method below one of the same class that isn't, unless the option `ignoreMethodNames` has either |
| StatelessSingleton | off | a class that extends nothing, has `@Singleton` or a single static field that holds its instance (of its own type, or untyped and named as the option `instanceRegex` says), and has no other field |
| SwallowThreadDeath | off | a `catch` of ThreadDeath that doesn't throw it again |
| SystemRunFinalizersOnExit | off | a call of `System.runFinalizersOnExit(...)` |
| UnsafeImplementationAsMap | off | a map cast to an interface or trait of the same file, `[run: { }] as Job`, without a key for each of its methods; not in test files |
| UseCollectMany | off | `collect { }.flatten()`, but where the closure ends in a call of `split`, `toArray`, `getBytes` or `listFiles`: they give an array, for which `collectMany` throws |
| UseCollectNested | off | a statement in the closure of a `collect` that calls `collect` on that closure's parameter |
| VolatileLongOrDoubleField | off | a `volatile` field declared as `long`, `Long`, `double` or `Double` |

None of these has a fix. Some change what other files see, such as a constructor's or a field's visibility. For others the code would do something else: `sort(false)` leaves the list as it was, and `collectMany` takes away one level of lists where `flatten()` takes away all. MissingOverrideAnnotation has none because a class can look different to the compiler, which then refuses the annotation.

Three of them are here so that a project's configuration carries over whole, and are of little use on a current JVM:

- VolatileLongOrDoubleField: reads and writes of a `volatile` `long` or `double` are atomic (Java Language Specification, 17.7). What isn't safe is `count++`, as with a `volatile` `int`.
- SystemRunFinalizersOnExit: Java 11 removed the method.
- NonFinalSubclassOfSensitiveInterface: it guards what a SecurityManager asks, which Java 24 disabled.

groovyfmt reads one file at a time, so four rules know less than CodeNarc does on compiled code, and report less:

- MissingOverrideAnnotation knows the methods of the classes and interfaces in the same file, and those of `Object`. It doesn't report `run()` in a class that implements `Runnable`, nor a method of a parent in another file.
- UnsafeImplementationAsMap knows the interfaces and traits in the same file.
- CloneWithoutCloneable leaves a class alone that extends or implements anything the file doesn't declare.
- AbstractClassWithoutAbstractMethod with `enhancedMode` knows the abstract classes in the same file.

CodeNarc in turn reports nothing for the first three where it can't resolve every class a file names, which is the rule rather than the exception when it runs on source alone.

Where they differ from CodeNarc on purpose:

- A class of the JDK counts by its full name too (`java.util.Optional`, `java.lang.System`), and doesn't where the file imports another class of that name. NoJavaUtilDate also reports where the file imports `java.util.Date`, and looks at the arguments of calls.
- AbstractClassWithPublicConstructor and PublicMethodsBeforeNonPublicMethods don't count a member with `@PackageScope` as public.
- AbstractClassWithoutAbstractMethod looks at the last part of a parent's name: `extends a.AbstractJob` is left alone. A trait declared `abstract` isn't a class.
- AssignCollectionSort and AssignCollectionUnique leave out a call without an object or on `this` or `super`, and one on a class (`Sorter.sort(a)`). `Boolean.FALSE` counts as `false` for both. A call with two arguments counts only with `true` first, as in Groovy, and one with a string, a list or a map, or on a `sorter`, sorts something else.
- EmptyMethodInAbstractClass and MissingOverrideAnnotation leave out static methods, which can't be overridden.
- The Jdbc rules report a name once for each place it is written, in a static import, a type argument, an array and a `catch` too.
- MissingOverrideAnnotation leaves out a method with default values unless all the methods the compiler makes of it override one. It also leaves out `setup()`, `cleanup()`, `setupSpec()` and `cleanupSpec()` of a Spock spec, which run in addition to those of the parent.
- NonFinalSubclassOfSensitiveInterface asks for the full name or an import, and leaves out abstract classes, interfaces, enums and anonymous classes.
- PublicMethodsBeforeNonPublicMethods compares the methods of one class, not those of all classes in the file.
- StatelessSingleton knows `@Singleton` without its package. An interface isn't a singleton.
- SwallowThreadDeath looks at each `catch` on its own, one inside another included, and takes `throw (Error) e` for a throw of `e`.
- UnsafeImplementationAsMap leaves out a map with a key or an entry that only the running code knows (`[(name): { }]`, `[*: others]`), and doesn't ask for `equals`, `hashCode` and `toString`.
- UseCollectMany leaves `a*.collect { }.flatten()` alone, which `collectMany` can't replace. UseCollectNested looks at closures with one parameter, and knows that an inner closure has an `it` of its own.

### Javadoc

| Rule | Default | Flags |
|---|---|---|
| JavadocConsecutiveEmptyLines | off | two or more empty lines in a row in a Javadoc comment. Fixable |
| JavadocEmptyAuthorTag | off | a `@author` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptyExceptionTag | off | a `@exception` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptyFirstLine | off | a Javadoc comment that starts with an empty line. Fixable |
| JavadocEmptyLastLine | off | a Javadoc comment that ends with an empty line. Fixable |
| JavadocEmptyParamTag | off | a `@param` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptyReturnTag | off | a `@return` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptySeeTag | off | a `@see` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptySinceTag | off | a `@since` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptyThrowsTag | off | a `@throws` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocEmptyVersionTag | off | a `@version` with nothing after it on its line, in a Javadoc comment. Fixable |
| JavadocMissingExceptionDescription | off | a `@exception` with only a name after it on its line, in a Javadoc comment |
| JavadocMissingParamDescription | off | a `@param` with only a name after it on its line, in a Javadoc comment |
| JavadocMissingThrowsDescription | off | a `@throws` with only a name after it on its line, in a Javadoc comment |

The rules look at a comment as CodeNarc does: only at one whose `/**` is alone on its line, and in it only at the lines that start with a `*`, up to the first with text that doesn't. Each rule reports the first place in a comment, and its fix does the others with it. The option `allowMultiline` of the rules on tags leaves a tag alone whose text starts on the next line.

Where they differ from CodeNarc on purpose:

- A `/**` in a string, or at the end of a line in another comment (`src/**`), starts no comment.
- The three rules on missing descriptions don't report an empty tag, for which there is a rule each. CodeNarc takes the `*` or `*/` on the next line for the name.
- With `allowMultiline`, a tag that has its text doesn't hide a later one in the same comment that has none.
- Where a line without a `*` follows, the report is on the line of the tag or of the last `*`, not below it.

### Grails

| Rule | Default | Flags |
|---|---|---|
| GrailsDomainGormMethods | off | a call of a GORM method such as `save()` or `list()` on a class of the file that implements `GormEntity`, or on one of its objects |
| GrailsDomainHasEquals | off | a domain class without `equals(Object)`, `@EqualsAndHashCode` or `@Canonical` |
| GrailsDomainHasToString | off | a domain class without `toString()`, `@ToString` or `@Canonical` |
| GrailsDomainReservedSqlKeywordName | off | a domain class, or a field of one that gets a column, named as a reserved word of SQL; a class only where the file has no `package` |
| GrailsDomainStringPropertyMaxSize | off | a String property of a domain class without `maxSize` or `size` in `constraints` and without `type` in `mapping` |
| GrailsDomainWithServiceReference | off | a field of a domain class whose name ends in `Service` |
| GrailsDuplicateConstraint | off | a second entry for the same property in the `constraints` of a domain class |
| GrailsDuplicateMapping | off | a second entry of the same name in the `mapping` of a domain class, its `columns` included |
| GrailsPublicControllerMethod | off | a public method of a controller, but for a static one |
| GrailsServletContextReference | off | `servletContext` in a controller or tag library; not where it only gives a file or path of the application, such as `servletContext.contextPath` or `getResource(...)` |
| GrailsStatelessService | off | a field of a service that isn't final; not a property declared with `def`, nor what the options leave out |

The rules on domain classes look at the files in `grails-app/domain`, GrailsStatelessService at those in `grails-app/services`, GrailsPublicControllerMethod at those in `grails-app/controllers`, and GrailsServletContextReference at these and those in `grails-app/taglib`. The option `applyToFilesMatching` names other files instead. GrailsPublicControllerMethod looks only at classes named `...Controller` and GrailsStatelessService only at those named `...Service`, unless `applyToClassNames` names others.

GrailsDomainGormMethods looks at every file, but needs a class that says it `implements GormEntity`. GORM adds that to a domain class when it is compiled, and one file doesn't show it. The object must be made on the spot (`new Book().save()`), cast, or a variable, field or parameter that the file declares with the class as its type.

GrailsMassAssignment is among the rules on [security](#security).

Where they differ from CodeNarc on purpose:

- GrailsDomainGormMethods also reports calls in a closure on a variable from outside of it, whose type CodeNarc doesn't know there.
- GrailsDomainHasEquals and GrailsDomainHasToString leave interfaces and anonymous classes alone, and the first one enums, which can't have an `equals` of their own. An annotation counts with its package too, `@groovy.transform.ToString`.
- GrailsDomainStringPropertyMaxSize reports on the line of the property's name, not of an annotation above it.
- GrailsDomainWithServiceReference leaves the constants of an enum alone.
- GrailsDuplicateConstraint and GrailsDuplicateMapping leave out calls whose name isn't in the text, such as `"$name" nullable: true`. In `importFrom Person, include: ['a', 'b']` the first one knows every name in the list, where CodeNarc knows only the first.
- GrailsPublicControllerMethod leaves out a method with `@PackageScope`.

### JUnit tests

| Rule | Default | Flags |
|---|---|---|
| JUnitLostTest | on | a public `void test...()` without an annotation that the file doesn't call, in a test class: one with a JUnit annotation on a member, or named `...Test`, `...Tests` or `...TestCase`. Not in a class that is abstract or has a parent or an annotation, nor in a file that imports nothing from `org.junit`, nor below a comment with the annotation, as in `// @Test` |
| ChainedTest | off | a call of a method `test...()` without arguments, on nothing or on `this`, in a test class; not of one that the file declares only as `private`, `static`, with parameters or with a result, and without `@Test` or the like, as it can't be a test, nor of one whose result is used, as a test has none |
| CoupledTestCase | off | a method called on another class named `...Test`, or a `new` one, in a test class |
| JUnitAssertAlwaysFails | off | `assertTrue`, `assertFalse`, `assertNull` or `assertNotNull` on a literal that it always fails for, in a test class |
| JUnitAssertAlwaysSucceeds | off | `assertTrue`, `assertFalse`, `assertNull` or `assertNotNull` on a literal that it never fails for, in a test class |
| JUnitAssertEqualsConstantActualValue | off | JUnit's `assertEquals` with a constant as the actual value, in a file named `...Test.groovy`, `...Tests.groovy`, `...TestCase.groovy` or `...Spec.groovy` that imports it from JUnit 4 or 5 |
| JUnitFailWithoutMessage | off | `fail()` or `Assert.fail()` without a message, in a test class |
| JUnitPublicField | off | a field marked `public` in a test class; not one with `@Rule` or `@ClassRule` |
| JUnitSetUpCallsSuper | off | a `setUp()` without `super.setUp()` in it, in a test class that extends another; not one marked `@Before`, `@BeforeEach`, `@BeforeClass` or `@BeforeAll` |
| JUnitStyleAssertions | off | `assertTrue`, `assertFalse`, `assertNull`, `assertNotNull` or `assertEquals`, called on nothing, `this` or `Assert`, in a test class |
| JUnitTearDownCallsSuper | off | a `tearDown()` without `super.tearDown()` in it, in a test class that extends another; not one marked `@After`, `@AfterEach`, `@AfterClass` or `@AfterAll` |
| JUnitUnnecessarySetUp | off | a `setUp()` that only calls `super.setUp()`, in a test class; not one marked `@Before` or the like |
| JUnitUnnecessaryTearDown | off | a `tearDown()` that only calls `super.tearDown()`, in a test class; not one marked `@After` or the like |
| JUnitUnnecessaryThrowsException | off | a `throws` on a public `void` method without parameters that is named `test...`, `setUp` or `tearDown`, or marked `@Test`, `@Before`, `@After`, `@BeforeClass`, `@AfterClass` or `@Ignore`, in a test class |
| SpockIgnoreRestUsed | off | a method marked `@IgnoreRest` in a class whose parent the option `specificationSuperclassNames` names (`*Specification`), or that `specificationClassNames` names |
| UseAssertEqualsInsteadOfAssertTrue | off | `assertTrue(a == b)` or `assertFalse(a != b)`, in a test class |
| UseAssertFalseInsteadOfNegation | off | `assertTrue(!a)`, in a test class |
| UseAssertNullInsteadOfAssertEquals | off | `assertEquals` with `null` as one of its two values, in a test class |
| UseAssertSameInsteadOfAssertTrue | off | `assertTrue(a.is(b))` or `assertFalse(a.is(b))`, in a test class |
| UseAssertTrueInsteadOfAssertEquals | off | `assertEquals` with `true` or `false` as one of its two values, in a test class; with the option `checkAssertStatements`, also `assert a == true` |
| UseAssertTrueInsteadOfNegation | off | `assertFalse(!a)`, in a test class |

A test class is one named `...Test`, `...Tests`, `...TestCase` or `...Spec`, or one that `applyToClassNames` lists. The code of a script or of an anonymous class is in no test class, also when the file is named `...Test.groovy`.

None of these has a fix. Another assertion takes other types (`assertTrue(!list)` works, `assertFalse(list)` has no such method), may not be imported, and fails in another way. A `throws`, a field or a `setUp()` can matter to a class in another file. SpockIgnoreRestUsed is also in the `spock` preset.

Where these differ from CodeNarc on purpose:

- JUnitLostTest leaves a class that extends another alone, which may be a JUnit 3 `TestCase` (CodeNarc reports it), and one with an annotation, such as `@Ignore`. It also leaves a test with its annotation commented out, as in `// @Test`, which someone turned off (CodeNarc reports it).
- An assertion can have its message last, as in JUnit 5: `assertTrue(a, 'why')`. CodeNarc always takes the first argument for the message, and so reports `'why'` as a value that is always true. groovyfmt goes by the static import of the method, or else by where the text is.
- A method that the file declares, such as its own `assertEquals` or `fail`, is no assertion of JUnit.
- JUnitSetUpCallsSuper and JUnitTearDownCallsSuper find the call anywhere in the method, as in `finally { super.tearDown() }`. They leave a class alone that extends nothing, where `super.setUp()` doesn't exist.
- CoupledTestCase takes only a name that starts with a capital for a class: not `Data.someTest.run()`, nor a class named `Test`, nor JUnit's `DynamicTest`.
- JUnitPublicField leaves the constants of an enum alone.
- Annotations count with their package too: `@org.junit.Test` is `@Test`.
- JUnitAssertEqualsConstantActualValue needs compiled classes in CodeNarc. groovyfmt goes by the imports: `assertEquals` imported from `org.junit.Assert` or `org.junit.jupiter.api.Assertions`, or called on one of these. It doesn't see a method that the class inherits. Of three arguments of JUnit 4's method, the actual value is the second or the third; where a literal doesn't show which, both have to be constants. JUnit 5's method always has it second, also when a message follows, which CodeNarc takes for the value. It also looks at calls inside other calls, such as `list.each { assertEquals(it, 1) }`, which CodeNarc passes over.

### Layout

| Rule | Default | Flags |
|---|---|---|
| BlankLineBeforePackage | off | a blank line before the `package` line, outside a comment. Fixable |
| BlockEndsWithBlankLine | off | a blank line before the `}` of a block, closure or `switch`. Fixable |
| BlockStartsWithBlankLine | off | a blank line after the `{` (or the `->`) of a block, closure or `switch`. Fixable |
| ClassEndsWithBlankLine | off | a class whose last member has no blank line after it; not a class on one line, or with nothing in it. Fixable |
| ClassStartsWithBlankLine | off | a class whose first member has no blank line before it; not a class on one line, or with nothing in it. Fixable |
| ClosureStatementOnOpeningLineOfMultipleLineClosure | off | a closure of several lines with a statement on the line of its `{`. Fixable |
| MissingBlankLineAfterImports | off | no blank line after the last import. Fixable |
| MissingBlankLineAfterPackage | off | no blank line after the `package` line. Fixable |
| MissingBlankLineBeforeAnnotatedField | off | a field with an annotation on a line above it, and no blank line (or comment) before that; not the first member of its class. Fixable |
| NoTabCharacter | off | a tab anywhere in the file, reported once, at the first |
| SpaceAfterCommentDelimiter | off | a comment whose text starts right after its `//`, `/*` or `/**`: `//text`, and not `//-----`. Fixable, but for commented-out code |
| SpaceBeforeCommentDelimiter | off | a comment right after code, `f()// text`. Fixable |
| TrailingComma | off | a list or map of several lines and more than one element, with its `]` on a line of its own and no comma after the last element. Fixable |

Which of CodeNarc's rules on layout are here, and which are the formatter's:

- A rule on the spaces within a line, on indentation, or on what formatting always does belongs to the formatter: running it is the fix. Those have no lint rule. `--import-codenarc` lists them with the setting that covers each ([migrating from CodeNarc](#migrating-from-codenarc)).
- The two rules on the spaces around a `//` or `/*` are lint rules: formatting leaves both spaces as written, with `normalize_spacing` too.
- A rule on where a line breaks, or on a single blank line, is a lint rule, since formatting leaves both as written. So is a rule that adds or removes a token.
- No layout rule asks for what formatting takes away. After `--lint --fix`, formatting may still have to indent the new lines; then neither changes anything more, whichever ran first. With `max_line_length`, formatting can break a list over several lines, which TrailingComma then wants a comma in; the next `--lint --fix` adds it, and formatting keeps it.

These rules never keep the fix of another rule from being made: a last import may go although a blank line is then missing, or no longer missing, after it.

Where these differ from CodeNarc on purpose:

- ClassStartsWithBlankLine and ClassEndsWithBlankLine don't ask for blank lines in a class with nothing in it, and find some that CodeNarc misses since it goes by where the class starts.
- BlankLineBeforePackage reports a run of blank lines once.
- The Block rules also look after a brace with a comment beside it, and at a block whose header takes several lines.
- The two rules on comments look at comments, where CodeNarc looks for `//` and `/*` in the text. So they also report a comment that CodeNarc leaves out, on a line with a quote or a `/` in it or at the start of the file, and nothing in a string or in the middle of a comment. As in CodeNarc, `//` after a `:` or a `$` isn't reported, since it is mostly part of a URL.
- TrailingComma asks for a comma only where the `]` is on a line after the last element, for maps as for lists, and doesn't take a comma after the `]` (`[..],`) for one before it.

### Braces

| Rule | Default | Flags |
|---|---|---|
| BracesForClass | off | a class, interface, trait, enum or record whose `{` is on a line of its own. Fixable |
| BracesForForLoop | off | a `for` loop whose `{` isn't on the line its `)` is on. Fixable |
| BracesForIfElse | off | an `if` whose `{` isn't on the line its `)` is on. Fixable |
| BracesForMethod | off | a method or constructor whose `{` isn't on the line its declaration ends on. Fixable |
| BracesForTryCatchFinally | off | a `try` whose `{` isn't on its line. Fixable |
| ElseBlockBraces | off | an `else` without braces; not `else if`. Fixable |
| ForStatementBraces | off | a `for` loop without braces. Fixable |
| IfStatementBraces | off | an `if` without braces. Fixable |
| WhileStatementBraces | off | a `while` loop without braces. Fixable |

The fix that adds braces keeps every other token, and leaves the statement on its line where it is on the line of the condition: `if (a) return` becomes `if (a) { return }`. A statement that starts there and goes on over more lines gets lines of its own. An `else` on a line of its own goes on the line of the new `}`.

There is no fix for a declaration (`if (a) def b = c`), a label, an empty statement, `else if`, a line that has more code on it after the statement, and braces with a comment beside them on the line that would move. Nor is there one where moving the brace changes what the code is: that of a trait in a class (Groovy 3 and later read `trait A` before a line break as a field) or, with `sameLine = false`, of a method in the body of an enum constant (Groovy 2.4 doesn't parse it).

A brace on the wrong line is a lint rule, not a setting of the formatter: formatting leaves it on the line it is on, so what these ask for stays, either way `sameLine` is set. Spaces that line up columns can come out differently by which of `--fix` and formatting runs first, since the braces move the columns; both ways settle. Where these differ from CodeNarc on purpose:

- An `else` is reported where it is, not at its `if`.
- BracesForClass leaves anonymous classes alone: with `sameLine = false` CodeNarc asks for a line break before the brace of `new A() {`, where Groovy doesn't take one.
- BracesForTryCatchFinally looks at `try (...)` too.
- BracesForForLoop goes by the line of the `)`, so a header of several lines isn't reported.
- With `validateFinally`, the `{` after `finally` goes by finallyOnSameLineAsOpeningBrace alone. CodeNarc also looks at what is set for `catch`.

### Types and conventions

| Rule | Default | Flags |
|---|---|---|
| ClassJavadoc | off | a class, interface or trait named as its file, without a Javadoc comment |
| ClosureAsLastMethodParameter | off | a call with a closure as its last argument, in the parentheses. Fixable |
| CompileStatic | off | a class, trait or enum without `@CompileStatic`, `@GrailsCompileStatic` or `@CompileDynamic`; not one in another class |
| FieldTypeRequired | off | a field or property without a type |
| ImplicitReturnStatement | off | a method with a return type other than `void` or `def` that ends without `return`; not one that ends in an `if`, a loop, a `switch`, a `try`, a `throw` or a `synchronized` block. Fixable |
| MethodParameterTypeRequired | off | a parameter of a method or constructor without a type |
| MethodReturnTypeRequired | off | a method without a return type |
| MisorderedStaticImports | off | a static import after one that isn't static. Fixable |
| NoDef | off | a variable, field, method or parameter without a type (`def`, `final x`, `static f()`); not a method whose name has a space in it. Fixable for a local variable with a constant, list or map ([fixing](#fixing)) |
| NoWildcardImports | off | an import of everything in a package or class: `import a.*`, `import static a.B.*` |
| VariableTypeRequired | off | a local variable without a type. Fixable when its value is a constant, list or map ([fixing](#fixing)) |

ClosureAsLastMethodParameter has no fix where there is a comment between the parentheses other than in an argument, where the closure is the only argument of a call that a longer statement starts with (`f({ }).g()`), or before a space in front of the `(`, which `normalize_spacing` removes. ImplicitReturnStatement has none where the last statement can't follow `return`: a call without parentheses (`println x`), a declaration, an `assert`, or one with a label. MisorderedStaticImports moves the static imports above the others (or below, with `comesBefore = false`), each group in the order it was in. It has no fix where an import has an annotation or a comment, shares its line, or has code between it and the next, nor where one name is imported both ways.

Where these differ from CodeNarc on purpose:

- NoDef looks at what has no type, so it finds `final x = 1` and a parameter without `def`, and no `def` in a comment or string.
- CompileStatic looks at declared classes, not at the script itself.
- ClosureAsLastMethodParameter looks only at the arguments in the parentheses, not at how the line ends.

### Duplicates

| Rule | Default | Flags |
|---|---|---|
| DuplicateListLiteral | off | a list of constants that the file already has; not in a test |
| DuplicateMapLiteral | off | a map of constants, or named arguments that are, that the file already has; not in a test |
| DuplicateNumberLiteral | off | a number other than 0 and 1 that the class, or the script, already has; not in a test, an annotation or the value of a static field |
| DuplicateStringLiteral | off | a string that the class, or the script, already has; not in a test, an annotation or the value of a static field, nor an empty one |

A number is the same however it is written (`99`, `99L`, `0x63`), and so is a string, but for its escapes. As in CodeNarc, what counts is an argument, an operand, an element of a list, the value in a map, and what is assigned or returned with `return`; a map's keys and the two results of `a ? b : c` don't. In an enum, a number with an `L` doesn't count either. With `ignoreStrings`, empty strings are left alone too.

### Jenkinsfiles

These rules catch what the Declarative Pipeline plugin rejects when a build starts. They check a top-level `pipeline { }` in either of these:

- a file named `Jenkinsfile`, `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `*-Jenkinsfile`, `*_Jenkinsfile`, `*.jenkinsfile` or `*.jenkins`
- any file whose first statement it is (after comments and imports)

They also check the pipelines of a shared library's steps: a `.groovy` file directly in a `vars` directory, where a `pipeline { }` in a top-level `call` method is checked, whether it stands in the method's body (after any other statements) or in a branch of an `if` there that picks one of several pipelines. Reports point at the lines in the file. A `pipeline { }` in a closure, a loop or a `try` inside `call`, or in a method with another name, is left alone.

```groovy
// vars/buildApp.groovy
def call(Map config) {
    config.label = config.label ?: 'linux'
    pipeline {
        agent { label config.label }
        stages { ... }
    }
}
```

Scripted pipelines (`node { }`) are left alone. Directory walks find pipelines named `Jenkinsfile`, `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `*-Jenkinsfile`, `*_Jenkinsfile`, `*.jenkinsfile` or `*.jenkins` ([which files](usage.md#which-files)); name other pipeline files on the command line, with `--force`. A script found by its `#!groovy` line is Groovy, not a pipeline by its name: the rules check it only when `pipeline { }` is its first statement.

The section lists follow the [syntax reference](https://www.jenkins.io/doc/book/pipeline/syntax/), and the plugin's own parser where they differ.

| Rule | Default | Flags |
|---|---|---|
| JenkinsMissingSection | on | a `pipeline` without `agent` or `stages`; `stages`, `parallel` or `matrix` without a stage; a stage with none of `steps`, `stages`, `parallel`, `matrix`; an empty `steps`, `post`, `when`, `environment`, `options`, `parameters`, `tools`, `triggers` or `libraries`, or an empty condition in `post`; a section, a stage or `script` without its block (`steps 'x'`); a `when` with only `beforeAgent` and the like; a `script` or `expression` block with nothing but comments |
| JenkinsConflictingSections | on | a second `pipeline { }` in a file, a section twice in the same block, or a stage with more than one of `steps`, `stages`, `parallel`, `matrix` |
| JenkinsUnknownSection | on | a name that isn't a section where it stands (`steps` directly in `pipeline`, `parameters` in a stage, a misspelled `post` condition, the pre-0.8 `properties` or `notifications`), anything but `stage` in `stages`, and `stage`, `properties` or a `parallel` beside other steps in `steps`; a `pipeline { }` in `steps`, or in `node { }` or the block of another step |
| JenkinsStatementOutsideSection | on | Groovy code (`def x = 1`, `if`, an expression) directly in `pipeline`, `stages`, a stage, `matrix`, `post`, `when`, `options`, `triggers` or `parameters`; in the last three also a name without parentheses (`timestamps` for `timestamps()`) or a call with a block; anything but `lib('name')` in `libraries` |
| JenkinsScriptRequired | on | `if`, `for`, `while`, `try`, `switch`, `def`, `return`, `throw`, `assert`, an assignment, a method call on an object (`log.info 'x'`) or a step named at run time (`"${name}" 'x'`) in `steps` (or in a block step inside it) without `script { }` |
| JenkinsUnknownWhenCondition | on | a `when` condition that isn't built in (`branch`, `expression`, `allOf` and so on), or that is only a name (`buildingTag` for `buildingTag()`, `expression` without a block) |
| JenkinsMisplacedOption | on | `parameters` or `triggers` inside `options`, or a pipeline-wide option (`buildDiscarder`, `disableConcurrentBuilds`, `skipStagesAfterUnstable`, ...) in a stage's `options` |
| JenkinsDuplicateStageName | on | two stages with the same name in one `stages` or `parallel` |
| JenkinsStageName | on | a stage with no name or two, or a name that isn't a plain string (`stage("Deploy ${env}")` is rejected) |
| JenkinsAgentForm | on | `agent` with no value, a bare `agent` other than `any` or `none`, or an `agent { }` block that is empty or names more than one agent type; two values; `docker` without an `image`, `node` or `label` without a label; an option with no value or two, other code, or an option that `docker`, `dockerfile` or `node` doesn't have |
| JenkinsParallelNesting | on | `parallel` or `matrix` in a stage that is already inside a `parallel` or `matrix` (at any depth of `stages`), and `agent` or `tools` on the stage that holds a `parallel` or `matrix` |
| JenkinsWhenNesting | on | `allOf` or `anyOf` with no condition in its block, `not` with other than one, any of the three given arguments, and a block of conditions under any other condition (`branch(...) { }`); `expression { }` takes code and is fine |
| JenkinsMatrixAxes | on | a `matrix` without `axes`; an empty `axes`, `excludes` or `exclude`; an axis without `name` or `values`, with a name that isn't a plain string made of letters, digits and `_`, a value that isn't a plain string or number, or a name or value given twice; an exclude axis with both `values` and `notValues` |
| JenkinsInputSection | on | a stage's `input { }` without `message`, with a field other than `message`, `id`, `ok`, `submitter`, `submitterParameter` and `parameters`, or with a field twice or without exactly one value |
| JenkinsEnvironmentEntry | on | an `environment` line that isn't `KEY = value` (a declaration with a value, `def KEY = 'v'` or `String KEY = 'v'`, counts as one, as Declarative reads it), a key that isn't letters, digits and `_` (not starting with a digit) or is set twice, and a value that isn't a quoted string, a literal, a method call or literals joined with `+` (`FOO = params.BAR` and `FOO = -BAR` are rejected; `FOO = "${params.BAR}"` is not), or that is `credentials(ID)` with a name for a string |
| JenkinsDuplicateOption | on | the same option twice in one `options`, or the same trigger twice in one `triggers` |
| JenkinsArguments | on | arguments that Jenkins rejects: a word left over after a step's (`sh "find -name "${n}""`, where a quote ends the string too early), one given twice, `${NAME}` without quotes, a `parallel` branch without a block, a missing or unknown one of a `when` condition (`branch patern: 'a'`), `failFast` or `beforeAgent` with something other than `true` or `false`, `parallel branches` or `parallel([a: { }])` in `steps`, a computed name (`(params.A): 'x'`) and a whole number too big for a `long`; in `options`, `triggers` and `parameters` also a method call on an object (`timeout(time: config.get('t'))`), a block, and `node`, `stage`, `parallel` or `properties` |
| JenkinsToolVersion | on | a `tools` line that isn't a tool type with exactly one installation name (`maven` alone, or two names) |
| JenkinsEnvBooleanComparison | on | `env.NAME == true` or `env.NAME != false` (either boolean, either side) in any file, scripted pipelines and library code included: Jenkins keeps environment variables as strings, so `==` is always false and `!=` always true. Not in a file that declares its own `env`: a variable, field, method, closure or catch parameter, loop variable, or a script binding `env = ...` |

The new rules above follow the plugin's parser (`ModelParser.groovy`) and validator (`ModelValidatorImpl.groovy`) and their messages. On the plugin's own test pipelines, the Jenkins rules now catch 81 of the 132 invalid ones (49 before). The other 51 need the installed plugins or a running Jenkins to judge: step, option, trigger, parameter and agent parameters and types, tool installations, script security, and validator extensions from test plugins. Of the 289 other test pipelines, the rules report 6, each one a pipeline a test expects to fail or a test marked `@Ignore` (a matrix without `axes`).

Option names and agent types aren't checked against a list. Plugins add their own, and any block-scoped step is a valid option. Step parameters aren't checked either.

### Gradle build scripts

These apply in `*.gradle` files.

| Rule | Default | Flags |
|---|---|---|
| GradleRemovedConfiguration | on | `compile`, `runtime`, `testCompile` or `testRuntime` dependencies, removed in Gradle 7.0 (the message names the replacement), in the project's `dependencies { }`: at the top level or in `allprojects`, `subprojects`, `project`, `configure` or `afterEvaluate` or a plugin callback (`plugins.withType(JavaPlugin) { }`, `pluginManager.withPlugin('java') { }`, `plugins.withId('java') { }`), not one inside another block, such as NeoGradle's `runs { configureEach { dependencies { runtime x } } }`, whose only configuration is `runtime`; not when the build declares a configuration of that name itself (`configurations { compile }`, `configurations.create('compile')`), or a `.gradle` script in the script's directory or one above it (up to the build's root) declares it in `allprojects { }` or `subprojects { }` or applies the script (`apply from:`) and declares it, or when the nearest `gradle/wrapper/gradle-wrapper.properties` (in the script's directory or above) pins a Gradle below 7.0, which still has them, or when nothing shows a Java plugin may be there: neither the script nor another `.gradle` script in its directory or one above it (up to the build's root) applies one (or a Grails plugin, which applies Groovy's) or a script (`apply from:`, which may), and the script declares no dependency in a configuration they make (`implementation`, `api`, `testImplementation`, ...). Then a plugin from elsewhere made the configuration, as gradle-hdvl's SystemVerilog plugin makes `compile` and `testCompile`. Fixable ([fixing](#fixing)) |
| GradleJcenter | on | `jcenter()`, deprecated in Gradle 7.0 and removed in 9.0. Fixable |
| GradleLeftShiftTask | on | `task name << { }`, removed in Gradle 5.0; quiet when the nearest `gradle/wrapper/gradle-wrapper.properties` (in the script's directory or above) pins a Gradle below 5.0, and reported when there is no wrapper. Fixable |
| GradleSpaceAssignment | on | Groovy DSL space assignment, `name value` for `name = value`, which Gradle 8.12 deprecated and Gradle 10 removes: `description`, `group` or `version` setting the project's property (at the top level, or in `allprojects`, `subprojects` or `project(':x')`), or `description` or `group` in a task's block (`task x { }`, `task x(type: T) { }`, `task('x') { }`, `tasks.register`, `tasks.create` or `tasks.named`), as a statement of its own: not `group 'a' version 'b'` or `version 'a' call()`, which Groovy reads as a call chain (`group('a').version('b')`), nor a line a `\` continues. Quiet when the nearest wrapper pins a Gradle before 8.12, and in `settings.gradle` and init scripts. Fixable |
| GradleDependencyTuple | off | a dependency in map notation, `implementation group: 'a', name: 'b', version: '1'`, where the string `'a:b:1'` says the same: only `group`, `name` and `version` keys (`group` and `name` required), each a plain string. Gradle 9.1 deprecated this notation; off by default as a style choice for builds on older Gradle. Fixable |
| GradleDependencyParentheses | off | a dependency in parentheses with no closure after it, `implementation('a:b:1')`, whose arguments (strings, names, dotted names, calls without a closure, named arguments, on one line) read the same without them (a style choice). Fixable |
| GradleDynamicVersion | off | a `+` or `latest.*` dependency version (whether to pin is a policy choice) |
| GradleRemovedApi | on | what a Gradle upgrade guide lists as removed, with the version and the replacement in the message: the `maven` plugin and the `uploadArchives` task (7.0, use `maven-publish`); the `findbugs`, `jdepend`, `osgi`, `announce`, `build-announcements` and `compare-gradle-builds` plugins (6.0) and the old JVM and JavaScript plugins (7.0); `configurations.compile`, `.runtime`, `.testCompile` and `.testRuntime` (7.0, unless the build declares that configuration, as in the cases GradleRemovedConfiguration lists, or an `if` or `?:` around it checks for it with `configurations.hasProperty('compile')` or `findByName`); and `archiveName`, `baseName`, `classifier`, `destinationDir`, `appendix` or `extension` set in an archive task's block (8.0, use `archiveFileName`, `archiveBaseName` and so on); and, under a wrapper pinning Gradle 9 or later, setting a project property the plugin conventions made (9.0): `sourceCompatibility`, `targetCompatibility`, `docsDirName`, `testResultsDirName`, `testReportDirName` (use `java { }`), `archivesBaseName`, `distsDirName`, `libsDirName` (use `base { }`), `mainClassName` (use `application { mainClass = ... }`), `applicationName`, `applicationDefaultJvmArgs`, `executableDir` (use `application { }`), `webAppDirName`, `appDirName`, `libDirName` and `projectReportDirName`, at the top level or in `allprojects`, `subprojects`, `project`, `configure` with an argument naming a project (`configure(subprojects)`, not `configure([tasks.compileJava])`) or `afterEvaluate` (and `mainClassName` in `application { }`, `archivesBaseName` in `base { }`; `archivesBaseName`, `distsDirName` or `libsDirName` in an archive task's block, `jar { }` or `tasks.jar { }`; any but `sourceCompatibility` and `targetCompatibility` in `java { }`; and any in a plugin callback, `pluginManager.withPlugin('java') { }`, `plugins.withId` or `plugins.withType`, all of which fall through to the project), unless the script makes it an extra property or a `gradle.properties` up to the wrapper's directory sets it; reading one too, or the read-only `docsDir`, `testResultsDir`, `testReportDir`, `applicationDistribution`, `webAppDir`, `deploymentDescriptor` and `projectReportDir` (9.0), or `libsDir` and `distsDir` (7.0, under no wrapper or one pinning 7 or later; use `base.libsDirectory`): as `project.libsDir` (also `"${project.libsDir}"`) outside a class, or bare at the top level, in `allprojects`, `subprojects`, `project`, `afterEvaluate` or a `withPlugin` or `withId` callback, or in an untyped task's block (`task x { }`, `tasks.register('x') { }`) or its `doLast { }` or `doFirst { }`, but not in a script method, a typed task's block or a closure with a parameter of that name, and not when the script or a `.gradle` script in a directory above it makes it an extra property, the script tests for it with `hasProperty('mainClassName')` (an extra property its subprojects may set), or a `gradle.properties` sets it, or it is in the `rename { }` of a `from('LICENSE') { }` in a `build*.gradle` with no such file beside it, which Gradle never runs; also under such a wrapper, `exec { }` and `javaexec { }` on the project or a build, settings or init script (9.0: bare, `exec({ })`, `project.exec { }` or `rootProject.exec { }`, anywhere but in a class or a script with its own `exec` method; inject ExecOperations, or use `providers.exec`) and `main` set in a JavaExec task's block (9.0, use `mainClass`), a task block typed `JavaExec` or `BootRun`, or `bootRun`; a report's `destination` set in a `reports { }` block or on `reports.` (`html.destination = f`, `xml.destination f`, `reports { junitXml { destination = f } }`; 9.0, set `outputLocation`; a read is left alone, as it fails on 8.x too); a copy spec's `fileMode` or `dirMode` in a Copy, Sync or archive task's block (also `processResources`, `processTestResources`, `installDist`), `copy { }`, `sync { }` or a child `from(x) { }` or `into(x) { }` in one of those or a distribution's `contents { }`, not a plugin's own spec such as nebula's `ospackage { }` (9.0, use `filePermissions { unix(...) }` and `dirPermissions { unix(...) }`, Gradle 8.3 and later); and the IDEA module's `testSourceDirs` and `testResourceDirs` in `idea { module { } }` or as `idea.module.testSourceDirs` (9.0, use `testSources.from(...)` and `testResources.from(...)`). Also under such a wrapper, in any `.gradle` script: `XmlSlurper`, `XmlParser` and `FileNameFinder` used bare, which found `groovy.util`'s through Groovy's default imports, unless the script imports that name (`import groovy.xml.XmlSlurper`, `import a.XmlSlurper`, `as XmlSlurper`) or the new package with `.*`, or declares a class of that name; and `groovy.util.XmlSlurper`, `groovy.util.XmlParser`, `groovy.util.FileNameFinder` and `groovy.util.slurpersupport` in an import or a qualified name. Gradle 9.0 runs scripts with Groovy 4, which moved them to `groovy.xml` (`groovy.ant` for `FileNameFinder`), so the script fails with "unable to resolve class XmlSlurper"; the new names are in Groovy 3, so Gradle 8 has them too. Also under such a wrapper, an import (static too) of an `org.gradle.util` class Gradle 9.0 removed, which fails the same way: `ClosureBackedAction`, `CollectionUtils`, `ConfigureUtil`, `DistributionLocator`, `GFileUtils`, `GUtil`, `NameMatcher`, `NameValidator`, `RelativePathUtil`, `SingleMessageLogger`, `TextUtil`, `VersionNumber` and `WrapUtil` (`GradleVersion`, `Path` and `Configurable` remain). An archive task's block is `jar`, `war`, `ear`, `bootJar`, `bootWar`, `shadowJar`, `sourcesJar`, `javadocJar`, `distZip` or `distTar` at the top level (or in `allprojects`, `subprojects`, `project`, `configure`, `afterEvaluate` or `tasks`), or a task block typed `Jar`, `Zip`, `Tar`, `War`, `Ear`, `ShadowJar`, `BootJar` or `BootWar`. Quiet when the nearest wrapper pins a Gradle older than the removal. Partly fixable: the classes Groovy 4 moved |

#### What the Gradle rules cover

The rules read the build script and the nearest wrapper version; they do not invoke Gradle or require the project to configure successfully. Where a script asks for the Gradle version itself, as in `if (gradleMajor < 7) { jcenter() }`, nothing in the branches of that `if` or `?:` is reported as removed or deprecated.

GradleSpaceAssignment reports only properties known to be properties where the script's delegate is known. Gradle deprecated space assignment for every property, but a name can also be a real method (`id 'x' version '1'` in `plugins { }`, a plugin extension's own `name(String)`), which one file can't tell apart, so `description 'x'` in a `jar { }` block, `version '1'` in a publication and any other property are not reported. On the Groovy build scripts of 8 field-trial checkouts (6,171 `*.gradle` files), it reported 322 places; a fixed-seed sample of 40 had no false positives. The two dependency rules apply to the calls in a `dependencies { }` block other than `add`, `project`, `platform` and the handler's other methods; their samples of 40 (of 456 and 10,372 reports) had none either.

Unused dependencies, undeclared dependencies, duplicate classes across jars and version recommendations all need the resolved dependency graph, so they are out of scope and require a linting tool that runs inside the Gradle build. Those tools and groovyfmt cover different ground and work alongside each other.

These rules apply to Groovy DSL build scripts (`*.gradle`). Kotlin DSL scripts (`build.gradle.kts`, `settings.gradle.kts`) are not linted or formatted.

### Spock specifications

These apply in classes whose superclass is `Specification` or ends in `Spec` or `Specification` (a project's base spec), and in a class with block labels whose superclass chain, through its own file and then the other files of its project (the nearest directory holding `.git` or a config file), reaches one. A class whose chain ends at a class extending nothing is not a spec. When neither can tell (a base from a library, or no project), a class with block labels is taken for a spec only in a file that imports from `spock.`. The fixture methods `setup`, `cleanup`, `setupSpec` and `cleanupSpec` are skipped, as Spock ignores labels there.

| Rule | Default | Flags |
|---|---|---|
| SpockBlockOrder | on | blocks in an order Spock refuses to compile (`then:` without `when:`, `when:` not followed by `then:`, `given:` after another block, anything but `and:`, `combined:` or `filter:` after `where:`), and labels that aren't Spock blocks |
| SpockDataTableColumns | on | a `where:` data table row with a different number of columns than the row above |
| SpockNestedBlock | on | a feature method (one with a quoted name) whose only block labels are inside a loop, an `if`, a `try` or a closure: Spock reads labels only at the top level of a method, so it never runs this one |
| SpockEmptyBlock | off | a `then:` or `expect:` block with no conditions, only a description (Spock accepts it, and Spock's own tests use empty blocks on purpose) |
| SpockUnassertedCondition | on | a comparison (`==`, `<`, `instanceof`, `in`), a predicate call on a receiver (`contains`, `containsAll`, `containsKey`, `containsValue`, `endsWith`, `equals`, `equalsIgnoreCase`, `hasErrors`, `hasNext`, `isAssignableFrom`, `isClosed`, `isEmpty`, `isPresent`, `matches`, `startsWith`, or `isDigit`, `isActive` and the like without arguments, not in an `assertThat(...)` chain), a property read on a plain path (`x.done`, `it?.valid`, `snapshots[0].terminal`, `this.ok`: names, properties and indexes that are literals or names, no call anywhere, not inside a `try`, which may be waiting for the read to throw), and `!`, `&&`, `||` over them, in a `then:` or `expect:` block nested in `if`/`else`, a loop, a `switch` case, `try`, `synchronized` or a closure passed to `each`, `eachWithIndex`, `reverseEach`, `forEach` or `times` (also in a `with { }` or `verifyAll { }`, and through Groovy's `it.with { }` in one); a predicate may be called without parentheses (`it.startsWith "y"`). The same below a `then:` or `expect:` label that is itself nested in one of these. Spock asserts only top-level statements, so the check never runs; write `assert`. Not reported inside `with { }` (Spock's `with(x) { }` or, at the top level, Groovy's `x.with { }`), `verifyAll { }`, `verifyEach`, `interaction { }`, argument constraints or `@Verify` / `@VerifyAll` helpers, which Spock asserts, or in a closure whose value its method returns (`every { }`, `find { }`) |

## Fixing

`groovyfmt --lint --fix` fixes, in place, what these rules flag:

- an `UnusedImport`, `DuplicateImport` or `ImportFromSamePackage` line is removed, with its line break, and only when nothing but whitespace or a `;` shares the line
- an `UnnecessarySemicolon` `;` is removed
- `Groovy24EmptyElement`: the extra comma is removed, with the whitespace back to the comma before it, `foo(a,,b)` becoming `foo(a,b)` (only the comma when a comment is between them). Groovy 2.4 drops the empty element, so the call, list or map is the one 2.4 already compiled, and Groovy 3 and later now accept it. It is fixed only when it is the only empty element in its brackets and no trailing comma follows: Groovy 2.4 rejects `foo(a,,,b)`, `foo(a,,b,,c)` and `[1,,2,]` as well, so code like that compiled nowhere, and it is only reported
- `UnnecessaryGString` (when turned on): `"text"` becomes `'text'` and `"""text"""` becomes `'''text'''`, the content kept as written. Groovy compiles both to the same String, and its escapes (`\t`, `\"`, a line-ending `\`) mean the same in either. A string holding a `\u` escape is only reported, since Groovy reads `\u0027` as a quote before it reads the string
- `LongLiteralWithLowerCaseL` (when turned on): the `l` becomes `L`
- `UnusedVariable`, for a declaration of one variable in a block, method or closure, without an annotation, and not in a `.nf` file:
  - its lines go when nothing is lost with the value: there is none, or it is a constant, a closure, or a list or map of these, that the variable's type takes without a cast. Not when a comment is in the code, on its line or on the line before, when other code shares the line, or when a method may return the value
  - `def x = foo()` becomes `foo()`, since the call may do something. Not with a type (`String x = foo()`), which casts the value and can fail, nor when the call doesn't start with a name (`(a + b).foo()`, `new A().foo()`), nor for a Spock mock, nor when a comment comes before the call. In a file that mentions Spock, Geb or a `Spec`, or has one of their blocks (`then:`, `expect:`, `waitFor`, `static at`), not in an `expect:` or `then:` block nor in a closure, where the call alone would be a condition
  - any other value (`p.name`, `a + b`, `new A()`) is only reported. So is `def a = 1, b = 2`
- `VariableTypeRequired` and `NoDef` (when turned on), on a local variable whose value shows its class: `def x = 'a'` becomes `String x = 'a'`, a number the class that Groovy gives it (`Integer`, `Long`, `BigDecimal` and so on), `true` a `Boolean`, `[]` a `List` and `[:]` a `Map`. `'a' + y` is a String, and the sum of a map and anything a Map, also when a variable with such a value comes first. Only when everything that the file assigns to a variable of that name is of the same class. Not in a file with `@CompileStatic` or `@TypeChecked`, nor in a `.nf` file, nor where `List`, `Map` or another of these names may be a class of the project: declared or imported in the file, or for `List` and `Map` with an `import a.*` of another package than `java.util` and `java.io`. A class `List` of the project in the same package isn't seen. Methods, parameters and fields are only reported
- `UnnecessarySelfAssignment` (when turned on), only for a local variable or parameter as an argument: `f(x = x)`, written for `f(x: x)`, becomes `f(x)`, which is what it does
- the [braces](#braces) rules (when turned on): braces around the statement, or the brace moves
- the [layout](#layout) rules (when turned on): the blank line is added or removed, and the comma added. Every token stays as it was but that comma. ClassStartsWithBlankLine and ClassEndsWithBlankLine are only reported where a member shares the line of the brace. For `ClosureStatementOnOpeningLineOfMultipleLineClosure` the statements go on lines of their own, indented as the file is
- `SpaceBeforeCommentDelimiter` and `SpaceAfterCommentDelimiter` (when turned on): a space is added, and the comment's text stays the same. Not after a `//` or `/*` with what may be code that is commented out (a call, a `=`, a brace or bracket, or a first word such as `def` or `return`), nor on the other lines of a run of `//` lines that has some, nor for `//noinspection`, `//region` and `//endregion`, which IntelliJ writes that way. These are only reported
- the rules on [unnecessary code](#unnecessary-code) (when turned on): the word or statement is removed, or the condition rewritten, where the code does the same without it on Groovy 2.4 to 5. No fix is offered where a comment would be lost, where it would rewrite a condition of over 1,000 characters, nor in these cases:
  - `UnnecessaryPublicModifier`, `UnnecessaryDefInMethodDeclaration` and `UnnecessaryDefInVariableDeclaration`: what is left would start with a type that Groovy could read as a call, `foo bar() { }` in a script, or have a name in quotes after a type, which groovyfmt's parser cannot read. For `def String x` without a value, groovyfmt's own parser can't tell. A `public` that is all that declares a method becomes `def`
  - `UnnecessaryReturnKeyword`: the value starts with `{`, `/` or `$`, or on another line, or is a call like `f { }`, without a receiver or parentheses, which groovyfmt's parser reads in another way as a statement; or the method is `void`, where a Jenkins pipeline returns the value but Groovy otherwise doesn't compile it
  - `UnnecessaryCatchBlock`: the `try` has no `finally`, and would be left with neither
  - `UnnecessaryConstructor`: the class is an inner one or has an annotation, or the constructor shares a line with other code or has an annotation or a comment before it
  - `UnnecessaryIfStatement` and `UnnecessaryTernaryExpression`: the condition isn't a comparison, `&&`, `||` or `!`, so its value may be another than `true` or `false`; or both answers are the same
  - `UnnecessaryNullCheck`: an argument of the call does more than read a name or a constant, since Groovy before 5 evaluates the arguments of `x?.f(g())` for a null `x` too; or the method or property has its name in quotes, `x."${g()}"()`, which every version evaluates
  - `UnnecessaryNullCheck` and `UnnecessaryNullCheckBeforeInstanceOf`: what is checked isn't surely a local variable or parameter: one declared before it, in a block, loop, `catch`, closure or method around it, and with a name that nothing outside of that has. It may be a property, whose getter would run once and not twice
- the rules on [unnecessary calls and literals](#unnecessary-calls-and-literals) (when turned on), with these limits:
  - `new Integer('5')` and the like (`Unnecessary...Instantiation`): fixed for plain decimal digits (not for `new Double('-0')`: before Groovy 4 `-0d` is 0.0), for `'true'` and `'false'`, and for a string. Not when the file asks whether two objects are the same one (`is`, `===`, `synchronized` and others), nor, for numbers and booleans, in a file with `@CompileStatic` or `@TypeChecked`, where `xs.remove(5)` takes an index, or when something is called on the object, or for a number outside of the range of a Float or Double. Before Groovy 4, where a class has both `f(Double)` and `f(double)`, `f(1.5d)` calls the second and `f(new Double('1.5'))` the first; the same goes for other numbers and booleans
  - `UnnecessaryGetter`: only on a variable that the file declares as a File, URL, URI, Thread or Throwable, and only the getters that class has in the JDK; and `getMessage`, `getLocalizedMessage`, `getCause`, `getStackTrace` and `getSuppressed` of a class named `...Exception` or `...Error`, outside of static compilation. Another method of such a class need not be a getter: `e.isRetryable()` of a `def` or, on Groovy 4 and later, a `Boolean isRetryable()` is no property. Not where the file declares the class with a parent that is no exception, such as a map
  - `UnnecessaryCallForLastElement`: only `xs[xs.size() - 1]`, on a local variable or parameter the file declares as a List
  - `UnnecessaryDotClass`: not before a further `.name` or `[`, nor in parentheses, where `(Foo) x` would be a cast. Nor when the file gives a value that name (a variable, field, enum constant, assignment, static import or getter), and after a dot only for a class in a package that starts as most do (`java.util.Date`, `org.a.B`) or that the file imports from, not `config.app.Main`, or for `Outer.Inner` when the file declares both: `Color.Red` may be a constant
  - `UnnecessaryCast`: not with type arguments, nor when something is called on the value. With `@CompileStatic` or `@TypeChecked` only to `int`, `long` or `String`, and of `new X()` without type arguments, as `[1]` is a `List<Integer>` there and `1` an `int`. Not for a list or map that is the argument of a call or operator, which may be another method for an ArrayList, nor `new X() as X` for a class that isn't surely the JDK's, as it may have an `asType`
  - `UnnecessaryPackageReference`: only for a class the file imports by name, or a common one of `java.lang`. A class of the file's own package comes before the others
  - `UnnecessaryToString`: only on a string constant, and on a string with `$` that is the value of a String variable or field. Another value may be null, and `null.toString()` is `'null'`
  - `UnnecessaryParenthesesForMethodCallWithClosure`: not for a name in upper case, nor for a call without a receiver over 4,000 characters long
- the [simplifications](#simplifications) (when turned on), with these limits, besides code with a comment in it or over 4,000 characters:
  - `ConsecutiveStringConcatenation` and `ConsecutiveLiteralAppends`: only strings in the same single or double quotes, without a `\` or, in double quotes, a `$`; and `append` only on a StringBuilder or StringBuffer that the file declares or makes
  - `ConfusingTernary`: not with another `?:` as one of the values
  - `CouldBeElvis`: only for a local variable or parameter (see `UnnecessaryNullCheck`), and not with `@CompileStatic` or `@TypeChecked`, when the value is a closure or lambda, when more code follows on the line, or in the `expect:` or `then:` block of a Spock feature, which takes no assignment. Not where a method may return the value of the statement: at the end of a block or script, before the `break` of a `switch`, and as a branch without braces
  - `IfStatementCouldBeTernary`: only where nothing follows it in its block, and only for two strings, two numbers of the same type, two lists or two maps, or one of these and `null`. Not with `@CompileStatic` or `@TypeChecked`, where `c ? [] : ['a']` has a type of its own
  - `InvertedCondition`: only `null == x`, and a string compared with a variable that the file declares as a String. For others `a == b` and `b == a` can call different methods
  - `InvertedIfElse`: only when both parts are blocks
  - `TernaryCouldBeElvis`: only for a local variable or parameter (see `UnnecessaryNullCheck`), as a call or the getter of a property may do something each time
- the rules on [Groovy's own syntax](#groovys-own-syntax) (when turned on), with these limits, besides code with a comment in it or over 4,000 characters:
  - `new ArrayList()` becomes `[]` and `new LinkedHashMap()` becomes `[:]`, which are the same classes. The other collections have no such literal. Not as the argument of a call without parentheses, where `f []` reads an index, nor right after a `?`, for the same reason, nor with `@CompileStatic` or `@TypeChecked`, where `[]` is a `List` and doesn't go in a `Serializable` or an `ArrayList`
  - `ExplicitCallTo...Method`: the operator calls the same method. Not with `@CompileStatic` or `@TypeChecked`, nor for `compareTo`, which `<=>` doesn't always call. `equals` only as `'a'.equals(x)`, which becomes `x == 'a'`, when `x` is a variable or parameter and the file declares each `x` as a String: `==` compares other objects in other ways, and `x.equals('a')` fails when `x` is null. Not `mod`, as `%` calls another method of a BigInteger on Groovy 5, nor before another word, as in `a.plus(b) is c`. Not in a statement that only multiplies or shifts, which in a Spock specification is an interaction: `1 * calc.plus(2) >> 7`. `x.getAt(y)` and `x.putAt(y, z)` only with a name or a constant as `y`, and `putAt` not where a method may return its value, nor in an `expect:` or `then:` block (see `CouldBeElvis`)
- the rules on [Javadoc](#javadoc) (when turned on): the empty line goes, or the line with the empty tag, and with it an empty line that would then come first, last or next to another. An empty tag stays where text below it belongs to it. It stays too, and so do several empty lines in a row, in a comment with `<pre`, ` ``` `, `{@snippet`, `{code` or `----`, where the lines may be part of an example
- `GradleRemovedConfiguration`: `testCompile` becomes `testImplementation`, `runtime` becomes `runtimeOnly` and `testRuntime` becomes `testRuntimeOnly`. `compile` becomes `implementation` for most builds but `api` for a dependency a library's own API exposes, which only the build's author knows, so it is fixed only when the config's `[lint]` table names the replacement: `gradle_compile_replacement = "implementation"` (or `"api"`). Without it the report stays, and its message says so. A rename is fixed only in a file that applies a Java plugin (`java`, `java-library`, `groovy`, `scala`, `application`, `war`, `java-gradle-plugin`, Kotlin JVM, Ratpack's `io.ratpack.ratpack-java` and `-groovy`, or Android's `com.android.application`, `.library`, `.dynamic-feature` and `.test`, by `apply plugin:` or in `plugins { }`), which makes the new configurations; a file whose plugins come from a parent's `allprojects` or a convention plugin is only reported, and the message says why. `compile` becomes `api` only in a file that applies `java-library` or `com.android.library`
- `GradleJcenter`: a plain `jcenter()` line in a `repositories { }` block becomes `mavenCentral()`, or is removed when the block already has a plain `mavenCentral()`. `jcenter { ... }` is left as it is
- `GradleLeftShiftTask`: `task name << { ... }` becomes `task name { doLast { ... } }`, the action kept as written (`task 'name' << { }` is left as it is, as is one with a comment between `<<` and `{` or a line break in it)
- `GradleRemovedApi`, on a class Groovy 4 moved: `groovy.util` becomes `groovy.xml` (`groovy.ant` for `FileNameFinder`) in an import or a qualified name, and a bare `XmlSlurper`, `XmlParser` or `FileNameFinder` gets its import, `import groovy.xml.XmlSlurper`, on a line of its own after the script's last import, or before its first statement when it has none (one import for all uses of a name). Its other reports are not fixed
- `GradleSpaceAssignment`: `name value` becomes `name = value`; the check makes sure the result assigns the same text to the same property, as a statement of its own
- `GradleDependencyTuple`: the map becomes the string, `implementation 'a:b:1'`, with the values' quotes
- `GradleDependencyParentheses`: the parentheses go, `implementation 'a:b:1'`. It is reported only when each argument starts with a letter, `_` or a quote, and the fixed statement must parse as the same call with the same arguments: without parentheses, `implementation [0, 1].first()` would index a property

A Gradle fix is made only where its report fires, so the wrapper version still decides: a build pinned to a Gradle that still has `testCompile` is left alone, as is a configuration the build declares itself (`configurations { runtime }`, `create('runtime')`, `register('runtime')` and the like in that block).

Where a limit above names `@CompileStatic` and `@TypeChecked`, groovyfmt looks for these words in the file, but not in its comments. Static compilation that a compiler configuration sets for the whole build (`groovyc --configscript`) isn't seen, so in such a build these fixes can leave code that doesn't compile or calls another overload.

Code over several lines keeps the parentheses it needs: without them, a line that starts with `+`, `-`, `(` or `[` would be a statement of its own, and Groovy 2.4 doesn't compile one that starts with `&&` or another operator.

A fix never drops a comment inside the code it replaces: such a place is only reported, as is an import with a comment in its name. A fix that fails the checks is dropped and its report stays; the file's other fixes are still made. Fixing repeats until a pass finds nothing more to fix (one pass per level of nested fixes), up to 16 passes. A file that needs more keeps the fixes of those 16, and what is left is still reported; run it again to go on. Fixes of two rules that only fail together wait for the next pass.

`ImplicitReturnStatement` adds the `return` that `UnnecessaryReturnKeyword` removes. While both are on, both report but neither is fixed; the file's other fixes are made.

An import from the file's own package is removed only when the file declares no class of the same name. An `UnnecessaryGroovyImport` is never removed, since it can be what beats a same-named class in the package, which one file can't show.

It then reports the violations that remain and exits 1 if any reaches the [fail level](#severity-and-the-exit-status). Plain `--lint` marks fixable violations with ` (fixable)` (`"fixable": true` in JSON). A rule turned off in the config is neither fixed nor reported.

```console
$ groovyfmt --lint --fix
src/A.groovy:4:1: UnusedImport: The [b.C] import is never referenced
fixed 4 violations in 1 files (DuplicateImport 1, UnnecessarySemicolon 2, UnusedImport 1)
1 violations in 3 files (UnusedImport 1)
```

As with formatting, each fix is checked before the file is written:

- the fixed file must parse cleanly
- its tokens outside the fixed code must be the original's
- its parse tree outside the fixed code must keep the original's shape, so removing a `;` can't join two statements or turn one into another's body, and a rewritten Gradle statement can't take in its neighbor
- a removed `UnusedImport`'s name (or alias) must not be left as a name anywhere in the file outside strings, comments and other imports' names
- linting it must find the original's other violations and nothing new, of the rules that are on

A file that fails a check is left as it was and listed as `path not fixed: <why>` on stderr. A file that doesn't parse is never fixed. Writes go through the same path as formatting, so symlinks, permissions, owners, hard links and `exclude` are handled the same way. Running it again changes nothing.

`--lint --fix --diff` prints the fixes as a diff and writes nothing ([command line](usage.md#diffs)).

### Choosing what to fix

`--fix=RULE,...` fixes only the rules named, and `--fix=-RULE,...`, with a `-` before each, everything but them. The rest is reported as usual.

```console
$ groovyfmt --lint --fix=UnusedImport,DuplicateImport
$ groovyfmt --lint --fix=-GradleSpaceAssignment
```

The rules go after `=`, since a separate word would be a path. A name that isn't a rule is an error, and so is a rule to fix that has no fix. Naming a rule doesn't turn it on: one that is off in a file's config is neither fixed nor reported there.

## Suppressing reports

A comment can turn rules off for part of a file. Without a rule list it covers every rule. Rule names are separated by commas or spaces, and `//` and `/* */` comments both work.

| Comment | Covers |
|---|---|
| `// groovyfmt-ignore [Rule, ...]` | its own line when there is code on it, before or after the comment; the line after the comment when there is none |
| `// groovyfmt-ignore-start [Rule, ...]` ... `// groovyfmt-ignore-end` | every line from the start comment to the end comment (or to the end of the file). `groovyfmt-ignore-end A` ends only the rule A, a bare one ends them all |

CodeNarc's own forms work unchanged, so a project moving from CodeNarc keeps its suppressions:

| Form | Covers |
|---|---|
| `// codenarc-disable [Rule, ...]` ... `// codenarc-enable [Rule, ...]` | each rule from the disable comment to the line before an enable comment that names it (or the end of the file); a bare `codenarc-enable` ends them all |
| `// codenarc-disable-line [Rule, ...]` | its own line |
| `@SuppressWarnings('Rule')`, `@SuppressWarnings(['A', 'B'])` | the class, method, constructor, field, enum constant or variable it annotates. On an import, on the package, or on a class that is all there is in the file (no other class in it or beside it, and no script), the whole file. `'all'` and `'CodeNarc'` mean every rule |

As in CodeNarc, a comment can have other text before the directive: `// NOPMD codenarc-disable-line UnusedImport`.

npm-groovy-lint's comments work too, with or without a `.groovylintrc.json`. A rule can have its category in front (`basic.DeadCode`), and `all` means every rule, as no rule at all does:

| Comment | Covers |
|---|---|
| `// groovylint-disable [Rule, ...]` ... `// groovylint-enable [Rule, ...]` | from the disable comment to an enable comment with exactly the same rules (or the end of the file) |
| `// groovylint-disable-line [Rule, ...]` | its own line |
| `// groovylint-disable-next-line [Rule, ...]` | the next line |

CodeNarc's SpockMissingAssert is [SpockUnassertedCondition](#spock-specifications) here. All of these forms, `groovyfmt-ignore` included, take either name, as does `--explain`.

CodeNarc reports an unused parameter on the line where its method starts, so a CodeNarc or npm-groovy-lint comment for that line covers all of the method's parameters.

A report is suppressed by the line it starts on. Suppressed reports are left out everywhere: the text, `github`, JSON and SARIF output, the exit status, `--lint --fix` (which doesn't fix them) and the language server.

The off-by-default rule `UnusedSuppression` reports a groovyfmt comment that suppresses nothing, and a CodeNarc or npm-groovy-lint comment or `@SuppressWarnings` naming a groovyfmt rule that it doesn't suppress. Other names, such as `unchecked` or CodeNarc-only rules, are left to their tools. It judges every rule, including ones turned off in the config.

Formatting has its own pair of comments, `// groovyfmt: off` and `// groovyfmt: on` ([formatting](formatting.md#turning-formatting-off)).

## Baseline

A baseline records the violations a repository has today, so the linter can be turned on for new code without fixing the old first.

```console
$ groovyfmt --lint --write-baseline
wrote 1204 violations in 312 files to .groovyfmt-baseline.json
```

With `baseline = ".groovyfmt-baseline.json"` in `.groovyfmt.toml`, or `--baseline FILE` on the command line, `--lint` then reports only violations that aren't in it, and exits 0 when those are all there is. The summary counts the ones the baseline held back and its stale entries (recorded violations that are gone):

```console
$ groovyfmt --lint
src/Build.groovy:12:5: DeadCode: This code can never run: ...
1 violations in 312 files (DeadCode 1), 1180 in the baseline, 24 stale baseline entries (--write-baseline drops them)
```

### Writing and updating it

`--write-baseline` writes to the first of these that is set:

1. `--write-baseline=FILE` (with `=`, since a separate word would be a path to lint)
2. the `--baseline` file
3. the config's `baseline`
4. `.groovyfmt-baseline.json` in the working directory

Run it again to drop stale entries. Entries for files the run didn't lint are kept.

- With `--strict`, stale entries fail the run (exit 1), so the baseline can only shrink. Fix a violation, then rewrite the baseline.
- `--lint --fix` leaves baselined violations alone (any violation of the same rule on a line the baseline recorded). Pass `--baseline ''` to ignore the baseline and fix them too.
- JSON and SARIF output leave baselined violations out, as they do suppressed ones. SARIF doesn't list them as suppressed results.

### The file

Each entry holds:

- the file's path relative to the baseline file's directory (with `/`)
- the rule
- a fingerprint of the text of the line the violation starts on, with whitespace runs collapsed so re-indenting doesn't matter
- its index among same-fingerprint violations of that rule in that file

Line numbers aren't recorded, so edits above a violation don't disturb it. Editing the line itself (beyond its spacing or its final `;`), or renaming or moving the file, makes its violations new.

The file is sorted JSON, the same on every machine, so it diffs cleanly in review:

```json
{"version":1,"entries":[
{"path":"src/Build.groovy","rule":"UnusedImport","fingerprint":"5f1c0d4a7b2e9c13","index":0}
]}
```

A baseline that isn't valid JSON, has another `version`, isn't a regular file or is over 10 MB is an error (exit 2), never silently ignored. The message names the file and the problem, never its content. Paths inside it are only compared as text, never opened.

### Trust

A config can come from an untrusted pull request. So its `baseline` must be a relative path inside the config's own directory, without `..` (anything else is a config error), and groovyfmt neither reads nor writes it through a symbolic link that leads out of that directory.

A file named on the command line (`--baseline FILE`, `--write-baseline=FILE`) is the user's own choice and can be anywhere.

The language server honors the config's baseline too. What it holds isn't published, and the server's fixes leave it alone.

### Adopting lint in an existing repository

1. `groovyfmt --rules` and turn off, in `.groovyfmt.toml`, any rule the project doesn't want.
2. `groovyfmt --lint --fix` to remove what can be removed safely.
3. `groovyfmt --lint --write-baseline` and commit `.groovyfmt-baseline.json`.
4. Add `baseline = ".groovyfmt-baseline.json"` to `.groovyfmt.toml`.
5. Run `groovyfmt --lint --strict` in CI, and rewrite the baseline whenever a fix leaves stale entries.

## Migrating from CodeNarc

`groovyfmt --import-codenarc <FILE>...` reads a CodeNarc configuration and prints the `[lint]` table of a `.groovyfmt.toml` that carries it over, then what it couldn't carry over, as TOML comments. A project with a `.groovylintrc.json` doesn't need it to get started: without a `.groovyfmt.toml`, groovyfmt [reads that file](configuration.md#npm-groovy-lints-configuration) with the same result. It writes nothing. Redirect the output to start a config:

```console
$ groovyfmt --import-codenarc config/codenarc/codenarc.xml > .groovyfmt.toml
```

It reads these formats:

- Ruleset XML: `<ruleset-ref>` with `<include>`, `<exclude>` and `<rule-config>`, and `<rule class="...">` with its properties.
- Groovy rulesets: `ruleset { }` holding `ruleset('...') { }` with `exclude` and `include`, rule names, `RuleName { property = value }` and `RuleName(property: value)`.
- `codenarc.properties`, whose `RuleName.enabled = false` lines turn rules off. Named with rulesets, it adjusts the rules they define, as in CodeNarc; alone it doesn't say which rules run, so the properties of the others are only listed.
- npm-groovy-lint's `.groovylintrc.json`, `.groovylintrc.yml` or `.groovylintrc.yaml`, or the `groovylintConfig` of a `package.json`, with its `extends` presets and its `rules`, where `"off"`, `enabled: false`, `disabled: true` and `severity: "off"` turn a rule off, and `"error"`, `"warning"` and `"info"` are its severity. An option whose value is a JSON list (`"ignoreNumbers": [0, 1]`) counts as the text CodeNarc wants, `"0,1"`; CodeNarc itself reads `[0` and `1]` there. With `codenarcRulesets`, those files are read instead of `rules`, as npm-groovy-lint does.

Excludes and includes take CodeNarc's wildcards (`Empty*`) and comma-separated lists. Each groovyfmt rule named after a CodeNarc rule comes out true or false as the configuration says. A rule the configuration doesn't enable comes out false, since CodeNarc wouldn't run it. groovyfmt's Jenkins, Gradle and Spock rules, UnusedSuppression, Groovy24EmptyElement, StringLeftShiftDiscarded, VoidMethodReturnsValue, UnescapedDollar and NegatedInCheck keep their defaults. From a `codenarc.properties` alone, only the rules it names are set.

CodeNarc's SpockMissingAssert has another name here, SpockUnassertedCondition. A configuration that turns it on sets SpockUnassertedCondition, with its severity and properties, and a comment on that line says so. One that doesn't leaves SpockUnassertedCondition at its default, as the other Spock rules.

The properties a configuration sets on a rule become its [options](#options) (`UnusedVariable = { ignoreVariableNames = "a,b" }`), those of npm-groovy-lint's presets included. In a Groovy ruleset, a string, several joined with `+`, a number and a boolean are read. Where a configuration has the same rule more than once with different properties, CodeNarc runs each; so does groovyfmt for the rules that can have [several settings](#options). For the others it takes the last, and says so.

A severity the configuration sets is carried over: npm-groovy-lint's `error`, `warning` and `info`, its presets' included, and CodeNarc's `priority` 1, 2 and 3, which npm-groovy-lint maps to the same three. A warning is written as `true`. A rule that npm-groovy-lint's configuration gives no severity has the one npm-groovy-lint shows for it, CodeNarc's own priority: `UnusedImport` is an info. In a CodeNarc configuration such a rule is a warning, as in groovyfmt's defaults. groovyfmt's own rules, which CodeNarc doesn't have, are warnings too. `fail_on` isn't set, since npm-groovy-lint takes its `--failon` on the command line. Both tools have the same default, `info`, so any report fails the run, and `--fail-on warning` counts what `--failon warning` does.

The report after the table lists, of the rules the configuration enables:

- the rules groovyfmt has no equivalent for yet
- CrapMetric, which needs a report on test coverage
- the rules that need type information, which CodeNarc runs only on compiled code (its enhanced rules, the Jenkins CPS rules and a few others; not MissingOverrideAnnotation, which groovyfmt has for what [one file shows](#classes-and-members)). They are out of scope for a tool that reads one file at a time. JUnitAssertEqualsConstantActualValue is carried over, as the imports of a file tell groovyfmt [enough](#junit-tests).
- the formatting rules the formatter covers, each with what covers it. Four need no setting: Indentation (`indent`, `continuation_indent`, `use_tabs`), TrailingWhitespace, ConsecutiveBlankLines and FileEndsWithoutNewline. Eighteen are [on spaces](#rules-on-spaces), which `normalize_spacing = true` covers. `indent` is set from Indentation's `spacesPerIndentLevel`, if that is a whole number from 1 to 16. CodeNarc's other formatting rules count as having no equivalent.
- the properties of the rules carried over that groovyfmt can't take, with why: it has no such option, the value is code (a variable of a Groovy ruleset) or the regular expression uses something it [doesn't support](#options)
- whatever it couldn't interpret: custom rules, statements in a Groovy ruleset other than the forms above (a ruleset is code, and isn't run), rules CodeNarc doesn't know (renamed or removed ones), and referenced rulesets it can't or won't read

With `-v` it also prints, on stderr, each ruleset read, each rule with whether it is on and where that comes from, and every property.

### Rules on spaces

`normalize_spacing` covers these: SpaceAfterCatch, SpaceAfterClosingBrace, SpaceAfterComma, SpaceAfterFor, SpaceAfterIf, SpaceAfterMethodCallName, SpaceAfterMethodDeclarationName, SpaceAfterNotOperator, SpaceAfterOpeningBrace, SpaceAfterSemicolon, SpaceAfterSwitch, SpaceAfterWhile, SpaceAroundClosureArrow, SpaceAroundMapEntryColon, SpaceAroundOperator, SpaceBeforeClosingBrace, SpaceBeforeOpeningBrace and SpaceInsideParentheses. It leaves some spacing [as written](formatting.md#left-as-written).

It is one style, so it is on or off as a whole. It is written, as `normalize_spacing = true`, where the configuration has the five rules on that bear on nearly every line: SpaceAfterComma, SpaceAroundOperator, SpaceAfterOpeningBrace, SpaceBeforeClosingBrace and SpaceBeforeOpeningBrace. A project with those on has asked for this style, and what the other rules add is little. Where one of the five is off, formatting would change spaces the project left free, in nearly every file, for the sake of a few others. There the setting is only suggested, as a comment above `[lint]`.

SpaceAroundMapEntryColon has options for what comes before and after the `:`. They become `map_entry_colon`: `key: value` where a space must follow, `key : value` where it must be there on both sides, and `key:value` where the rule is on without options, which is what it asks for then. With the rule off, `key: value` is written.

### Limits

- Nothing is run and nothing is fetched.
- The rulesets CodeNarc bundles (`rulesets/basic.xml` and so on) and npm-groovy-lint's presets come from tables generated from CodeNarc 4.0.0 and npm-groovy-lint 19.0.3 by `scripts/codenarc-data.py`.
- Any other ruleset a configuration references is read only from inside the directory of the file named on the command line. It is looked up from the referencing file's directory and the directories above it, since CodeNarc reads `file:` paths from where the build runs. URLs (`http:` and the like), absolute paths and paths that lead out of that directory, symlinks included, are reported and skipped.
- The XML reader takes CodeNarc's ruleset schema only. It refuses DTDs, entities other than XML's own and character references, and nesting deeper than 8.
- Files over 1 MiB are refused, and rulesets may reference each other at most 8 deep. A directory, FIFO or device named as a ruleset is never opened.
- Each file is read once however often it is referenced. An import that would follow more than 10,000 references, read more than 256 files or 16 MiB in all, or take more than 16 MiB for its references with the rules they copy, stops with an error.
- Text from a configuration (paths, values, statements) is printed with control characters escaped and `##[` defused, so it stays inside its comment and can't pass for a CI workflow command.
- The exit status is 0 when it printed a table, and 2 when a file can't be read or isn't a CodeNarc configuration.

### On real configurations

About 120 open source projects hold 37 CodeNarc configurations in 25 of them: ruleset XML, Groovy rulesets and `.groovylintrc.json`. It reads all 37. When groovyfmt had 92 rules, one that includes CodeNarc's rulesets wholesale set about 45 to 51 of them on and left 150 to 300 enabled CodeNarc rules without an equivalent, most of them naming, size, style and Javadoc rules. Eight have something it can't interpret: custom rules, rules CodeNarc has since removed (`UnnecessarySubstring`, `GrailsSessionReference`), and local variables a Groovy ruleset uses for property values.
