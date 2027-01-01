//! Declarative Jenkins pipelines: the structure the pipeline-model-definition plugin checks
//! when a build starts, so a mistake shows up here instead of minutes into a run.
//!
//! Section lists follow https://www.jenkins.io/doc/book/pipeline/syntax/ and, where the two
//! differ, the plugin's own parser and validator (`ModelParser.groovy`, `ModelValidatorImpl.groovy`
//! in https://github.com/jenkinsci/pipeline-model-definition-plugin), which is what runs:
//! `libraries`, `failFast`, `input` and the `notBuilt` and `isRestartedRun` conditions are
//! accepted there but not all listed in the reference.
//!
//! Only a declarative pipeline is checked: a top-level `pipeline { }` in a file named
//! `Jenkinsfile`, `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `*-Jenkinsfile`,
//! `*_Jenkinsfile`, `*.jenkinsfile` or `*.jenkins`, or in any file whose first statement it is,
//! and a `pipeline { }` in a top-level `call` method of a shared library step
//! (`vars/*.groovy`): directly in its body, after any other statements, or in an `if` branch.
//! Scripted pipelines (`node { }`) are never checked.

use super::ast::{
    Call, Lazy, Source, call, first_named, is_comment, only_named, operator, statements, unparen,
    variables,
};
use super::{Rule, Violation, at, constant_value, has_interpolation, quoted};
use crate::text;
use std::collections::HashSet;
use std::path::Path;
use tree_sitter::Node;

pub(super) const RULES: &[Rule] = &[
    // Declarative Jenkins pipelines (src/lint/jenkins.rs)
    Rule {
        name: "JenkinsMissingSection",
        default: true,
        description: "pipeline without agent or stages, stages without a stage, a stage with none of steps, stages, parallel, matrix, a section without its block",
        why: "A declarative pipeline needs `agent` and `stages`, each `stages` needs a stage, and each stage needs `steps`, `stages`, `parallel` or `matrix`; Jenkins rejects the file when the build starts, after the push.",
        bad: "pipeline {\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsConflictingSections",
        default: true,
        description: "a section twice in one block, or a stage with more than one of steps, stages, parallel, matrix",
        why: "Jenkins rejects a section given twice in one block, and a stage with more than one of `steps`, `stages`, `parallel` and `matrix`, when the build starts.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n            steps {\n                sh 'make test'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n                sh 'make test'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsUnknownSection",
        default: true,
        description: "a section that doesn't belong where it is in pipeline, stage, matrix, post or stages",
        why: "A section in the wrong place (`steps` directly in `pipeline`, `parameters` in a stage) or a misspelled one fails validation when the build starts.",
        bad: "pipeline {\n    agent any\n    steps {\n        sh 'make'\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsStatementOutsideSection",
        default: true,
        description: "Groovy code directly in pipeline, stages, stage, matrix, post or when instead of in steps",
        why: "Declarative pipelines only allow sections where Groovy code would otherwise go; code belongs in `steps` (inside `script { }` when it isn't a step) or in `environment`.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            def target = 'all'\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsScriptRequired",
        default: true,
        description: "if, for, while, try, switch, def, return, an assignment or a method call on an object directly in steps without script { }",
        why: "`steps` takes steps only: `if`, loops, `try`, `def` and assignments must be wrapped in `script { }`, or the build fails to start.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            steps {\n                if (env.BRANCH_NAME == 'main') {\n                    sh 'make deploy'\n                }\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            steps {\n                script {\n                    if (env.BRANCH_NAME == 'main') {\n                        sh 'make deploy'\n                    }\n                }\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsUnknownWhenCondition",
        default: true,
        description: "a when condition that isn't built in",
        why: "A `when` condition that isn't built in (a typo such as `branchName`) fails validation when the build starts.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            when {\n                branchName 'main'\n            }\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            when {\n                branch 'main'\n            }\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsMisplacedOption",
        default: true,
        description: "parameters or triggers in options, or a pipeline-wide option in a stage's options",
        why: "`parameters` and `triggers` are sections of their own, not options, and some options apply only to the whole pipeline; Jenkins rejects them in the wrong place.",
        bad: "pipeline {\n    agent any\n    options {\n        triggers {\n            cron('H 2 * * *')\n        }\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    triggers {\n        cron('H 2 * * *')\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsDuplicateStageName",
        default: true,
        description: "two stages with the same name in one stages or parallel block",
        why: "Stage names must be unique within their block; Jenkins rejects duplicates, and the stage view can't tell them apart.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n        stage('Build') {\n            steps {\n                sh 'make test'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n        stage('Test') {\n            steps {\n                sh 'make test'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsStageName",
        default: true,
        description: "a stage with no name, or a name that isn't a plain string",
        why: "A declarative stage needs a name that is a plain string; an interpolated name (`\"Deploy ${env}\"`) is rejected.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage(\"Deploy ${params.TARGET}\") {\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            steps {\n                sh \"make deploy TARGET=${params.TARGET}\"\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsAgentForm",
        default: true,
        description: "agent with no value, an empty or multi-type block, or a bare type other than any and none",
        why: "`agent` takes `any`, `none` or a block naming one agent type; anything else fails validation when the build starts.",
        bad: "pipeline {\n    agent docker\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent {\n        docker {\n            image 'gcc:13'\n        }\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsParallelNesting",
        default: true,
        description: "parallel or matrix inside a stage that is already inside parallel or matrix, or agent or tools on a stage holding parallel or matrix",
        why: "Jenkins runs one level of parallel stages: a parallel or matrix inside another one is rejected, and so are agent and tools on the stage that holds them, since that stage runs nothing itself. Source: the Declarative Pipeline validator (ModelValidatorImpl, messages NoNestedWithinNestedStages, AgentInNestedStages, ToolsInNestedStages).",
        bad: "pipeline {\n    agent none\n    stages {\n        stage('Test') {\n            agent any\n            parallel {\n                stage('Unit') {\n                    steps {\n                        sh 'make test'\n                    }\n                }\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent none\n    stages {\n        stage('Test') {\n            parallel {\n                stage('Unit') {\n                    agent any\n                    steps {\n                        sh 'make test'\n                    }\n                }\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsWhenNesting",
        default: true,
        description: "allOf or anyOf with no condition, not without exactly one, arguments to them, or a block of conditions under another condition",
        why: "Only allOf, anyOf and not nest conditions: allOf and anyOf need at least one, not exactly one, and none of them takes arguments. Any other condition given a block is rejected when the build starts. Source: the Declarative Pipeline validator (ModelValidatorImpl, messages NestedWhenWithoutChildren, NestedWhenWrongChildrenCount, NestedWhenNoArgs, NoNestedWhenAllowed).",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            when {\n                not {\n                    branch 'dev'\n                    branch 'test'\n                }\n            }\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            when {\n                not {\n                    anyOf {\n                        branch 'dev'\n                        branch 'test'\n                    }\n                }\n            }\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsMatrixAxes",
        default: true,
        description: "a matrix without axes, an axis without a valid name or values, a repeated axis name or value, an empty excludes or exclude",
        why: "A matrix needs `axes`, each axis a `name` that is a valid variable name and `values` that are plain strings, with no name or value given twice; `excludes` and each `exclude` must not be empty, and an exclude axis takes `values` or `notValues`, not both. Jenkins rejects anything else when the build starts. Source: the Declarative Pipeline parser and validator (ModelParser, ModelValidatorImpl, messages RequiredSection, NoAxes, DuplicateAxisName, DuplicateAxisValue, NoExcludes, MatrixExcludeAxisValuesOrNotValues).",
        bad: "pipeline {\n    agent none\n    stages {\n        stage('Test') {\n            matrix {\n                axes {\n                    axis {\n                        name 'OS'\n                        values 'linux', 'mac', 'linux'\n                    }\n                }\n                stages {\n                    stage('Unit') {\n                        steps {\n                            sh 'make test'\n                        }\n                    }\n                }\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent none\n    stages {\n        stage('Test') {\n            matrix {\n                axes {\n                    axis {\n                        name 'OS'\n                        values 'linux', 'mac'\n                    }\n                }\n                stages {\n                    stage('Unit') {\n                        steps {\n                            sh 'make test'\n                        }\n                    }\n                }\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsInputSection",
        default: true,
        description: "a stage input without message, with a field other than message, id, ok, submitter, submitterParameter, parameters, or a field twice",
        why: "A stage's `input` needs a `message`, takes only the fields message, id, ok, submitter, submitterParameter and parameters, each once with one value; Jenkins rejects anything else when the build starts. Source: the Declarative Pipeline parser and validator (ModelParser.parseInput, messages InvalidInputField, MultipleOfSection, MissingInputMessage).",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            input {\n                text 'Deploy to production?'\n            }\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Deploy') {\n            input {\n                message 'Deploy to production?'\n            }\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsEnvironmentEntry",
        default: true,
        description: "an environment line that isn't KEY = value, a key that isn't a valid name or is set twice, or a value that isn't a string, literal or method call",
        why: "`environment` takes only `KEY = value` lines with unique keys made of letters, digits and `_`. A value must be a quoted string, a literal, a method call such as credentials('id'), or quoted strings joined with `+`; a bare `env.X` or `params.X` is rejected when the build starts (write \"${params.X}\"). Source: the Declarative Pipeline parser and validator (ModelParser.parseEnvironment, messages InvalidEnvironmentValue, InvalidEnvironmentConcatValue, InvalidEnvironmentOperation, DuplicateEnvVar, InvalidIdentifierInEnv).",
        bad: "pipeline {\n    agent any\n    environment {\n        TARGET = params.TARGET\n    }\n    stages {\n        stage('Deploy') {\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    environment {\n        TARGET = \"${params.TARGET}\"\n    }\n    stages {\n        stage('Deploy') {\n            steps {\n                sh 'make deploy'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsDuplicateOption",
        default: true,
        description: "the same option or trigger twice in one options or triggers block",
        why: "An option or trigger given twice in one block is rejected when the build starts, so the second one never silently wins. Source: the Declarative Pipeline validator (ModelValidatorImpl, messages DuplicateOptionName, DuplicateTriggerName).",
        bad: "pipeline {\n    agent any\n    options {\n        timeout(time: 1, unit: 'HOURS')\n        timeout(time: 2, unit: 'HOURS')\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    options {\n        timeout(time: 2, unit: 'HOURS')\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'make'\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsArguments",
        default: true,
        description: "a word left over after a step's arguments, an argument twice, ${NAME} without quotes, a parallel branch without a block, a when condition's wrong arguments, failFast or beforeAgent that isn't true or false",
        why: "Jenkins rejects such arguments when the build starts. A quote inside a string of the same quotes is the usual reason for a word left over: the string ends there, and the rest is no part of the step.",
        bad: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh \"find -name \"${NAME}\" -delete\"\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    stages {\n        stage('Build') {\n            steps {\n                sh \"find -name '${NAME}' -delete\"\n            }\n        }\n    }\n}",
        fixable: false,
    },
    Rule {
        name: "JenkinsToolVersion",
        default: true,
        description: "a tools entry that isn't a tool type with exactly one installation name",
        why: "Each line of `tools` names a tool type and one installation, as in maven 'maven-3.9'; a bare type or a second argument is rejected when the build starts. Source: the Declarative Pipeline parser (ModelParser.parseTools, messages ExpectedTool, NoArgForTool, TooManyArgsForTool).",
        bad: "pipeline {\n    agent any\n    tools {\n        maven\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'mvn package'\n            }\n        }\n    }\n}",
        good: "pipeline {\n    agent any\n    tools {\n        maven 'maven-3.9'\n    }\n    stages {\n        stage('Build') {\n            steps {\n                sh 'mvn package'\n            }\n        }\n    }\n}",
        fixable: false,
    },
];

const PIPELINE: &[&str] = &[
    "agent",
    "stages",
    "environment",
    "options",
    "parameters",
    "triggers",
    "tools",
    "post",
    "libraries",
];
const STAGE: &[&str] = &[
    "agent",
    "when",
    "steps",
    "post",
    "options",
    "input",
    "tools",
    "environment",
    "parallel",
    "matrix",
    "failFast",
    "stages",
];
const MATRIX: &[&str] = &[
    "axes",
    "excludes",
    "agent",
    "when",
    "post",
    "options",
    "input",
    "tools",
    "environment",
    "stages",
];
const POST: &[&str] = &[
    "always",
    "changed",
    "fixed",
    "regression",
    "aborted",
    "failure",
    "success",
    "unstable",
    "unsuccessful",
    "cleanup",
    "notBuilt",
];
/// Built-in `when` conditions, plus the `before*` flags that sit beside them.
const WHEN: &[&str] = &[
    "branch",
    "buildingTag",
    "changelog",
    "changeset",
    "changeRequest",
    "environment",
    "equals",
    "expression",
    "tag",
    "not",
    "allOf",
    "anyOf",
    "triggeredBy",
    "isRestartedRun",
    "beforeAgent",
    "beforeInput",
    "beforeOptions",
];
/// Job properties and pipeline-wide options: the validator rejects them in a stage's `options`
/// (StageOptions takes only wrappers and options whose descriptor allows stages).
const PIPELINE_ONLY_OPTIONS: &[&str] = &[
    "buildDiscarder",
    "disableConcurrentBuilds",
    "disableResume",
    "durabilityHint",
    "overrideIndexTriggers",
    "preserveStashes",
    "quietPeriod",
    "parallelsAlwaysFailFast",
    "disableRestartFromStage",
    "skipStagesAfterUnstable",
];
/// The ways a stage can say what it runs; it needs exactly one.
const RUNS: &[&str] = &["steps", "stages", "parallel", "matrix"];
/// Blocks nested deeper than this (`dir { dir { ... } }`, stages in stages, `allOf` in
/// `anyOf`) aren't checked: the checks recurse, and a worker thread's stack is 2 MiB.
/// Real pipelines nest a few levels.
const MAX_DEPTH: usize = 64;

/// The first line of a statement, for messages.
fn head<'a>(n: Node, src: &'a Source<'a>) -> std::borrow::Cow<'a, str> {
    quoted(text(n, src).lines().next().unwrap_or("").trim())
}

pub(super) fn check(path: &Path, src: &str, source: &Lazy, root: Node, v: &mut Vec<Violation>) {
    let name = &*path
        .file_name()
        .map_or(std::borrow::Cow::Borrowed(""), |n| n.to_string_lossy());
    let named = crate::is_jenkinsfile(name);
    let mut c = root.walk();
    let mut top = root.named_children(&mut c).filter(|n| {
        !n.kind().contains("comment")
            && !matches!(n.kind(), "import_declaration" | "package_declaration")
    });
    let mut found = false;
    if named {
        let declarative = root
            .named_children(&mut root.walk())
            .any(|n| n.kind() == "pipeline_statement");
        for n in top {
            if n.kind() == "pipeline_statement" {
                another(n, found, v);
                pipeline(source, n, v);
                found = true;
            } else {
                in_a_block(source, n, declarative, 0, v);
            }
        }
    } else if let Some(p) = top.next().filter(|n| n.kind() == "pipeline_statement") {
        pipeline(source, p, v);
        top.filter(|n| n.kind() == "pipeline_statement")
            .for_each(|n| another(n, true, v));
    }
    if named || !library_step(path) {
        return;
    }
    let mut c = root.walk();
    for m in root.named_children(&mut c).filter(|m| {
        m.kind() == "method_declaration"
            && m.child_by_field_name("name")
                .is_some_and(|n| text(n, src) == "call")
    }) {
        if let Some(body) = m.child_by_field_name("body") {
            step_pipelines(source, body, 0, v);
        }
    }
}

/// Reports a second `pipeline { }` at the top level of a file.
fn another(p: Node, found: bool, v: &mut Vec<Violation>) {
    if found {
        v.push(at(
            p,
            "JenkinsConflictingSections",
            "A Jenkinsfile holds one pipeline { }, and this is another; merge them or move it to a file of its own".into(),
        ));
    }
}

/// Reports a `pipeline { }` in the block of a step at the top level, such as `node { }`. In a
/// file with a pipeline at its top level (`declarative`), Jenkins looks no deeper than that one.
fn in_a_block(src: &Source, n: Node, declarative: bool, depth: usize, v: &mut Vec<Violation>) {
    let Some(c) = call(n, src).filter(|c| {
        depth <= MAX_DEPTH
            && !c.name.contains('.')
            && (!declarative || depth == 0 && c.name == "node")
    }) else {
        return;
    };
    let Some(body) = c.body else { return };
    for p in statements(body, src) {
        if p.kind() == "pipeline_statement" {
            v.push(at(
                p,
                "JenkinsUnknownSection",
                format!(
                    "pipeline {{ }} goes at the top level of a Jenkinsfile, not in {} {{ }}; its agent and options sections do what a step around it would",
                    quoted(c.name)
                ),
            ));
        } else {
            in_a_block(src, p, declarative, depth + 1, v);
        }
    }
}

/// Whether `c` is a name alone, without parentheses, arguments or a block: `timestamps`.
fn is_bare(c: &Call) -> bool {
    c.args.is_empty()
        && c.body.is_none()
        && c.node
            .named_child(0)
            .is_some_and(|x| x.kind() == "identifier")
}

/// The pipelines in a `call` method's body, directly or in the branches of an `if`, the way a
/// step picks one of several (`if (type == 'web') { pipeline { } } else { pipeline { } }`).
/// One in a closure, a loop or a `try` is left alone.
fn step_pipelines(src: &Source, n: Node, depth: usize, v: &mut Vec<Violation>) {
    if depth > MAX_DEPTH {
        return;
    }
    let mut c = n.walk();
    for s in n.named_children(&mut c) {
        match s.kind() {
            "pipeline_statement" => pipeline(src, s, v),
            "block" | "if_statement" => step_pipelines(src, s, depth + 1, v),
            _ => {}
        }
    }
}

/// Whether Jenkins runs the file as a pipeline, by its name, by what is at its top level
/// (`pipeline { }`, `node { }`, `library` or `@Library`, or a `return this` at its end, which hands
/// the script to the pipeline that loads it), or as a class of a shared library. The last looks
/// on disk.
pub(super) fn is_pipeline(path: &Path, src: &Source) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy());
    let root = src.root();
    name.is_some_and(|n| crate::is_jenkinsfile(&n))
        || library_step(path)
        || root.named_children(&mut root.walk()).any(|n| {
            let t = text(n, src);
            let first = t.split(|c: char| !(c.is_alphanumeric() || c == '_')).next();
            n.kind() == "pipeline_statement"
                || !n.kind().ends_with("_declaration") && matches!(first, Some("node" | "library"))
                || t.starts_with("@Library")
        })
        || returns_itself(src)
        || library_class(path)
}

/// Whether the last statement of a script is `return this`, as in a file for the step `load`.
fn returns_itself(src: &Source) -> bool {
    let root = src.root();
    let mut c = root.walk();
    let last = root
        .named_children(&mut c)
        .filter(|n| !is_comment(*n))
        .last();
    last.is_some_and(|n| {
        n.kind() == "return_statement"
            && first_named(n).is_some_and(|x| text(unparen(x), src) == "this")
    })
}

/// A class of a shared library: under a `src` directory with a `vars` beside it that has a step.
fn library_class(path: &Path) -> bool {
    let Ok(path) = std::path::absolute(path) else {
        return false;
    };
    let path = crate::config::normalize(&path);
    let mut sources = path.ancestors().skip(1).filter(|d| d.ends_with("src"));
    sources.any(|src| {
        let steps = std::fs::read_dir(src.with_file_name("vars"));
        let mut steps = steps.into_iter().flatten().flatten();
        steps.any(|e| library_step(&e.path()))
    })
}

/// A shared library's global step, `vars/<name>.groovy`, whose `call` method Jenkins runs
/// when a Jenkinsfile names the step. Only files directly in `vars` are steps.
pub(crate) fn library_step(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "groovy")
        && std::path::absolute(path).is_ok_and(|p| {
            p.parent()
                .and_then(|d| d.file_name())
                .is_some_and(|d| d == "vars")
        })
}

/// Reads the sections of a block: reports statements that aren't sections, names not in
/// `allowed` and repeats, and returns the sections.
fn sections<'a>(
    src: &'a Source<'a>,
    body: Node<'a>,
    allowed: &[&str],
    what: &str,
    v: &mut Vec<Violation>,
) -> Vec<Call<'a>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for s in statements(body, src) {
        let Some(c) = call(s, src) else {
            v.push(at(
                s,
                "JenkinsStatementOutsideSection",
                format!(
                    "`{}` is not a section; {what} holds only {}. Code goes in a stage's steps {{ }} (inside script {{ }}) or outside pipeline {{ }}",
                    head(s, src),
                    allowed.join(", ")
                ),
            ));
            continue;
        };
        if !allowed.contains(&c.name) {
            v.push(at(
                s,
                "JenkinsUnknownSection",
                unknown(c.name, what, allowed),
            ));
            continue;
        }
        if !seen.insert(c.name) {
            v.push(at(
                s,
                "JenkinsConflictingSections",
                format!("`{}` appears more than once in this {what}", quoted(c.name)),
            ));
        }
        out.push(c);
    }
    out
}

fn unknown(name: &str, what: &str, allowed: &[&str]) -> String {
    let hint = match name {
        "properties" | "jobProperties" | "wrappers" => {
            format!("`{name}` was replaced by options {{ }} in Declarative Pipeline 0.8")
        }
        "notifications" | "postBuild" => {
            format!("`{name}` was replaced by post {{ }} in Declarative Pipeline 0.8")
        }
        "stage" => "a stage goes inside stages { }".into(),
        "steps" | "parallel" | "matrix" => format!("`{name}` goes inside a stage"),
        "parameters" | "triggers" | "libraries" => {
            format!("`{name}` belongs directly in pipeline {{ }}, not in {what}")
        }
        _ => format!("`{name}` is not a section of {what}", name = quoted(name)),
    };
    format!("{hint}; {what} takes {}", allowed.join(", "))
}

fn pipeline(src: &Source, p: Node, v: &mut Vec<Violation>) {
    let Some(body) = p.child_by_field_name("body") else {
        return;
    };
    let secs = sections(src, body, PIPELINE, "pipeline { }", v);
    for need in ["agent", "stages"] {
        if !secs.iter().any(|c| c.name == need) {
            let what = if need == "agent" {
                "`agent` (use `agent none` to pick agents per stage)"
            } else {
                "`stages`"
            };
            v.push(at(
                p,
                "JenkinsMissingSection",
                format!("pipeline {{ }} has no {what}, which Declarative Pipeline requires"),
            ));
        }
    }
    children(src, &secs, false, false, 0, v);
}

/// Checks the sections found in a pipeline, stage or matrix. `nested`: inside a `parallel`
/// or `matrix` (at any depth of `stages`), where another one is rejected.
fn children(
    src: &Source,
    secs: &[Call],
    in_stage: bool,
    nested: bool,
    depth: usize,
    v: &mut Vec<Violation>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in secs {
        if c.body.is_none() && !matches!(c.name, "agent" | "failFast") {
            v.push(at(
                c.node,
                "JenkinsMissingSection",
                format!("`{n}` needs a block: {n} {{ ... }}", n = c.name),
            ));
            continue;
        }
        // the validator rejects these when empty
        if matches!(
            c.name,
            "steps"
                | "post"
                | "when"
                | "environment"
                | "options"
                | "parameters"
                | "tools"
                | "triggers"
                | "libraries"
        ) && c.body.is_some_and(|b| statements(b, src).is_empty())
        {
            v.push(at(
                c.node,
                "JenkinsMissingSection",
                format!(
                    "`{} {{ }}` is empty, which Jenkins rejects; fill it in or remove it",
                    c.name
                ),
            ));
            continue;
        }
        match c.name {
            "agent" => agent(src, c, v),
            "options" => options(src, c, in_stage, v),
            "when" => {
                if let Some(b) = c.body {
                    when(src, b, depth + 1, v);
                }
            }
            "post" => {
                if let Some(b) = c.body {
                    for cond in sections(src, b, POST, "post { }", v) {
                        match cond.body {
                            Some(b) if !statements(b, src).is_empty() => {
                                steps(src, b, depth + 1, v);
                            }
                            _ => v.push(at(
                                cond.node,
                                "JenkinsMissingSection",
                                format!(
                                    "`{}` in post {{ }} needs a block with at least one step",
                                    cond.name
                                ),
                            )),
                        }
                    }
                }
            }
            "stages" | "parallel" => {
                if let Some(b) = c.body {
                    let nested = nested || c.name == "parallel";
                    stages(src, c.name, b, nested, depth + 1, v);
                }
            }
            "matrix" => {
                if let Some(b) = c.body {
                    let secs = sections(src, b, MATRIX, "matrix { }", v);
                    if !secs.iter().any(|s| s.name == "stages") {
                        v.push(at(
                            c.node,
                            "JenkinsMissingSection",
                            "matrix { } has no `stages`, which it requires".into(),
                        ));
                    }
                    // JenkinsMissingSection leaves a missing `axes` alone (it once read an
                    // ignored plugin test as valid); the validator requires it
                    // (ModelValidatorImpl: RequiredSection "axes").
                    if !secs.iter().any(|s| s.name == "axes") {
                        v.push(at(
                            c.node,
                            "JenkinsMatrixAxes",
                            "matrix { } has no `axes`, which it requires; add axes { axis { name 'X'; values 'a', 'b' } }".into(),
                        ));
                    }
                    matrix(src, &secs, v);
                    children(src, &secs, true, true, depth + 1, v);
                }
            }
            "input" => {
                if let Some(b) = c.body {
                    input(src, c.node, b, v);
                }
            }
            "environment" => {
                if let Some(b) = c.body {
                    environment(src, b, v);
                }
            }
            "triggers" => {
                if let Some(b) = c.body {
                    duplicate_names(src, b, "triggers", v);
                    entries(src, b, "triggers", v);
                }
            }
            "parameters" => {
                if let Some(b) = c.body {
                    entries(src, b, "parameters", v);
                }
            }
            "tools" => {
                if let Some(b) = c.body {
                    tools(src, b, v);
                }
            }
            "libraries" => {
                if let Some(b) = c.body {
                    libraries(src, b, v);
                }
            }
            "steps" => {
                if let Some(b) = c.body {
                    steps(src, b, depth + 1, v);
                }
            }
            _ => {}
        }
    }
}

fn stages(
    src: &Source,
    what: &str,
    body: Node,
    nested: bool,
    depth: usize,
    v: &mut Vec<Violation>,
) {
    let mut names = HashSet::new();
    let mut any = false;
    for s in statements(body, src) {
        let Some(c) = call(s, src) else {
            v.push(at(
                s,
                "JenkinsStatementOutsideSection",
                format!(
                    "`{}` is not a stage; {what} {{ }} holds only stage blocks. Code goes in a stage's steps {{ }} (inside script {{ }})",
                    head(s, src)
                ),
            ));
            continue;
        };
        if c.name != "stage" {
            v.push(at(
                s,
                "JenkinsUnknownSection",
                format!(
                    "`{}` is not a stage; {what} {{ }} holds only stage('name') {{ }} blocks (steps go in a stage's steps {{ }})",
                    quoted(c.name)),
            ));
            continue;
        }
        any = true;
        if let Some(n) = stage(src, &c, nested, depth, v)
            && !names.insert(n.clone())
        {
            v.push(at(
                s,
                "JenkinsDuplicateStageName",
                format!("Stage name '{n}' is used twice in this {what} {{ }}; Jenkins rejects duplicates", n = quoted(&n)),
            ));
        }
    }
    if !any {
        v.push(at(
            src.parent(body).unwrap_or(body),
            "JenkinsMissingSection",
            format!(
                "{what} {{ }} has no stage; add at least one stage('name') {{ steps {{ ... }} }}"
            ),
        ));
    }
}

/// Checks a stage; returns its name when it's a valid literal.
fn stage(
    src: &Source,
    c: &Call,
    nested: bool,
    depth: usize,
    v: &mut Vec<Violation>,
) -> Option<String> {
    let name = match c.args.first().map(|&a| unparen(a)) {
        None => {
            v.push(at(
                c.node,
                "JenkinsStageName",
                "This stage has no name; write stage('Build') { ... }".into(),
            ));
            None
        }
        Some(a)
            if (a.kind() == "string_literal" && !has_interpolation(a))
                || a.kind() == "identifier" =>
        {
            constant_value(a, src)
        }
        Some(a) => {
            v.push(at(
                a,
                "JenkinsStageName",
                format!(
                    "Declarative Pipeline needs a stage name that is a plain string, not `{}`; GStrings and expressions are rejected",
                    head(a, src)
                ),
            ));
            None
        }
    };
    if let [_, more, ..] = c.args[..] {
        v.push(at(
            more,
            "JenkinsStageName",
            "A stage takes one name and a block".into(),
        ));
    }
    let Some(body) = c.body else {
        v.push(at(
            c.node,
            "JenkinsMissingSection",
            "`stage` needs a block: stage('Build') { steps { ... } }".into(),
        ));
        return name;
    };
    let secs = sections(src, body, STAGE, "stage { }", v);
    let runs: Vec<&Call> = secs.iter().filter(|s| RUNS.contains(&s.name)).collect();
    let label = name
        .as_deref()
        .map_or_else(String::new, |n| format!(" '{n}'", n = quoted(n)));
    if runs.is_empty() {
        v.push(at(
            c.node,
            "JenkinsMissingSection",
            format!(
                "Stage{label} has nothing to run; it needs one of steps, stages, parallel or matrix"
            ),
        ));
    } else if runs.len() > 1 && runs.iter().any(|r| r.name != runs[0].name) {
        v.push(at(
            runs[1].node,
            "JenkinsConflictingSections",
            format!(
                "Stage{label} has both `{}` and `{}`; a stage takes exactly one of steps, stages, parallel or matrix",
                runs[0].name, runs[1].name
            ),
        ));
    }
    // ModelValidatorImpl.validateElement(ModelASTStage): NoNestedWithinNestedStages first,
    // then (with one kind of run) AgentInNestedStages and ToolsInNestedStages
    let fan = runs
        .iter()
        .find(|r| matches!(r.name, "parallel" | "matrix"));
    if let Some(f) = fan {
        if nested {
            v.push(at(
                f.node,
                "JenkinsParallelNesting",
                format!(
                    "`{}` can't go in a stage that is itself inside parallel or matrix; Jenkins allows one level",
                    f.name
                ),
            ));
        } else if runs.iter().all(|r| r.name == f.name) {
            for s in secs.iter().filter(|s| matches!(s.name, "agent" | "tools")) {
                v.push(at(
                    s.node,
                    "JenkinsParallelNesting",
                    format!(
                        "`{}` is not allowed in stage{label}, which holds {}; put it in the stages inside",
                        s.name, f.name
                    ),
                ));
            }
        }
    }
    for s in secs.iter().filter(|s| s.name == "failFast") {
        if !matches!(s.args[..], [a] if unparen(a).kind() == "boolean_literal") {
            v.push(at(
                s.node,
                "JenkinsArguments",
                "`failFast` takes true or false".into(),
            ));
        }
    }
    children(src, &secs, true, nested, depth, v);
    name
}

/// Plain Groovy statements directly in `steps { }` (or a post condition) are rejected: only
/// steps may go there, and code needs a `script { }` around it.
fn steps(src: &Source, body: Node, depth: usize, v: &mut Vec<Violation>) {
    if depth > MAX_DEPTH {
        return;
    }
    let all = statements(body, src);
    let mut before = None;
    for &s in &all {
        // `echo "x" y`: more on the line of the step before, which Groovy reads as one statement
        let end = before.replace(src.argument(s).unwrap_or(s).end_byte());
        if let Some(end) = end
            && src[end..s.start_byte()]
                .chars()
                .all(|c| matches!(c, ' ' | '\t'))
        {
            // once a line
            if !v.last().is_some_and(|l| {
                l.rule == "JenkinsArguments" && l.line == at(s, "", String::new()).line
            }) {
                v.push(at(
                    s,
                    "JenkinsArguments",
                    format!(
                        "`{}` is left over after the step before it; a quote inside a string of the same quotes ends the string",
                        head(s, src)
                    ),
                ));
            }
            continue;
        }
        if let Some(c) = call(s, src) {
            arguments(src, &c, v);
        }
        if s.kind() == "pipeline_statement" {
            v.push(at(
                s,
                "JenkinsUnknownSection",
                "pipeline { } goes at the top level of a Jenkinsfile, not in steps".into(),
            ));
            continue;
        }
        // steps the validator blocks in steps (BlockedStepsAndMethodCalls)
        let blocked = match call(s, src).map(|c| c.name) {
            Some("stage") => "a stage goes in stages { }, not in steps",
            Some("properties") => {
                "properties can't be used in steps; use options, parameters and triggers"
            }
            Some("parallel") if all.len() > 1 => {
                "parallel must be the only step in its steps { }; use parallel stages or wrap it in script { }"
            }
            _ => "",
        };
        if call(s, src).is_some_and(|c| c.name == "script" && c.body.is_none()) {
            v.push(at(
                s,
                "JenkinsMissingSection",
                "`script` needs a block: script { ... }".into(),
            ));
            continue;
        }
        if !blocked.is_empty() {
            v.push(at(s, "JenkinsUnknownSection", blocked.into()));
            continue;
        }
        if call(s, src)
            .is_some_and(|c| c.name == "script" && c.body.is_some_and(|b| is_empty_block(b)))
        {
            v.push(at(
                s,
                "JenkinsMissingSection",
                "`script { }` is empty, which Jenkins rejects; fill it in or remove it".into(),
            ));
            continue;
        }
        if computed_name(s, src) {
            v.push(at(
                s,
                "JenkinsScriptRequired",
                format!(
                    "Declarative steps can't hold a step whose name is made at run time (`{}`); wrap it in script {{ ... }}",
                    head(s, src)
                ),
            ));
            continue;
        }
        // a block step's body holds steps too (`dir('x') { ... }`); `script` holds code
        if let Some(c) = call(s, src)
            && c.name != "script"
            && let Some(b) = c.body
        {
            steps(src, b, depth + 1, v);
            continue;
        }
        let what = match s.kind() {
            "if_statement" => "if",
            "for_statement" | "for_in_statement" => "for",
            "while_statement" | "do_while_statement" => "while",
            "try_statement" => "try",
            "local_variable_declaration" => "a variable declaration",
            "return_statement" => "return",
            "throw_statement" => "throw",
            "assert_statement" => "assert",
            _ if on_an_object(s, src) => "a method call on an object",
            "expression_statement" => match s.named_child(0).map(|e| e.kind()) {
                Some("assignment_expression") => "an assignment",
                Some("switch_expression") => "switch",
                _ => continue,
            },
            _ => continue,
        };
        v.push(at(
            s,
            "JenkinsScriptRequired",
            format!(
                "Declarative steps can't hold {what} (`{}`); wrap it in script {{ ... }}",
                head(s, src)
            ),
        ));
    }
}

/// Whether the block `b` has nothing in it but comments.
fn is_empty_block(b: Node) -> bool {
    let mut c = b.walk();
    b.children(&mut c)
        .all(|x| is_comment(x) || matches!(x.kind(), "{" | "}"))
}

/// Whether the statement `s` calls a step by a string with `${ }` in it: `"${name}" 'x'`,
/// `this."${name}"()`.
fn computed_name(s: Node, src: &Source) -> bool {
    let called = match s.kind() {
        "command_chain" => s.child_by_field_name("receiver"),
        "expression_statement" => s
            .named_child(0)
            .filter(|e| e.kind() == "method_invocation")
            .and_then(|e| e.child_by_field_name("function")),
        _ => None,
    };
    let name = called.and_then(|f| {
        if f.kind() != "field_access" {
            return Some(f);
        }
        f.child_by_field_name("object")
            .filter(|o| text(*o, src) == "this")?;
        f.child_by_field_name("field")
    });
    name.map(unparen)
        .is_some_and(|n| n.kind() == "string_literal" && has_interpolation(n))
}

/// The name of a named argument, `None` for one that is computed.
fn argument_name<'a>(a: Node, src: &'a Source) -> Option<&'a str> {
    let key = a
        .child_by_field_name("key")
        .filter(|k| a.kind() == "named_argument" && !has_interpolation(*k))?;
    matches!(key.kind(), "identifier" | "string_literal")
        .then(|| text(key, src).trim_matches(['\'', '"']))
}

/// Whether `n` is `${NAME}` outside a string, which Groovy reads as a call of `$`.
fn bare_placeholder(n: Node, src: &Source) -> bool {
    n.kind() == "method_invocation"
        && n.child_by_field_name("function")
            .is_some_and(|f| text(f, src) == "$")
}

/// Whether the name of the named argument `a` is computed: `(params.NAME): 'x'`,
/// `"${name}": 'x'`. `(name): 'x'` isn't: Jenkins takes the word for the name.
fn computed_argument_name(a: Node) -> bool {
    let Some(key) = a
        .child_by_field_name("key")
        .filter(|_| a.kind() == "named_argument")
    else {
        return false;
    };
    let name = unparen(key);
    match name.kind() {
        "string_literal" => has_interpolation(name),
        "field_access" | "method_invocation" | "binary_expression" | "ternary_expression" => true,
        _ => false,
    }
}

/// Whether `n` is a whole number that no `long` holds.
fn is_too_big(n: Node, src: &Source) -> bool {
    let t = text(n, src).replace('_', "");
    let digits = t.strip_suffix(['g', 'G']).unwrap_or(&t);
    // 0x10 and 010 are written in another base
    n.kind() == "number_literal"
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit())
        && digits.parse::<i64>().is_err()
}

fn too_big(n: Node, src: &Source) -> Violation {
    at(
        n,
        "JenkinsArguments",
        format!(
            "`{}` is too big; Jenkins takes whole numbers up to {}",
            head(n, src),
            i64::MAX
        ),
    )
}

fn computed_argument(a: Node, src: &Source) -> Violation {
    at(
        a,
        "JenkinsArguments",
        format!(
            "The name of an argument must be a plain word or string, not computed (`{}`)",
            head(a, src)
        ),
    )
}

/// The arguments of an option, trigger or parameter, and of the calls in them
/// (ModelParser.parseMethodCall, BlockedStepsAndMethodCalls).
fn call_arguments(src: &Source, args: &[Node], what: &str, depth: usize, v: &mut Vec<Violation>) {
    if depth > MAX_DEPTH {
        return;
    }
    for &a in args {
        if computed_argument_name(a) {
            v.push(computed_argument(a, src));
        }
        let value = unparen(a.child_by_field_name("value").unwrap_or(a));
        if is_too_big(value, src) {
            v.push(too_big(value, src));
        }
        let msg = if value.kind() == "closure" {
            format!("An argument in {what} {{ }} can't be a block")
        } else if value.kind() != "method_invocation" {
            continue;
        } else if bare_placeholder(value, src) {
            let w = head(value, src);
            format!("`{w}` works only inside a string; write \"{w}\"")
        } else {
            let Some(f) = value.child_by_field_name("function") else {
                continue;
            };
            let name = text(f, src);
            if f.kind() != "identifier" {
                if f.child_by_field_name("object")
                    .is_some_and(|o| text(o, src) == "this")
                {
                    continue;
                }
                format!(
                    "`{w}` is a method call on an object, which Jenkins rejects in {what} {{ }}; set a variable before pipeline {{ }} and use that",
                    w = head(value, src)
                )
            } else if matches!(name, "node" | "stage" | "parallel" | "properties") {
                format!("`{name}` can't be used in {what} {{ }}")
            } else {
                let mut inner = Vec::new();
                if let Some(list) = value.child_by_field_name("arguments") {
                    let mut c = list.walk();
                    inner.extend(list.named_children(&mut c).filter(|x| !is_comment(*x)));
                }
                inner.extend(value.child_by_field_name("closure"));
                call_arguments(src, &inner, what, depth + 1, v);
                continue;
            }
        };
        v.push(at(value, "JenkinsArguments", msg));
    }
}

/// The arguments of a step (ModelParser.parseArgumentList, parseParallel).
fn arguments(src: &Source, c: &Call, v: &mut Vec<Violation>) {
    let placeholder = |n: Node| {
        let what = head(n, src);
        at(
            n,
            "JenkinsArguments",
            format!("`{what}` works only inside a string; write \"{what}\""),
        )
    };
    if c.name == "$" {
        v.push(placeholder(c.node));
        return;
    }
    let all_named = c.args.iter().all(|a| a.kind() == "named_argument");
    // `parallel branches`, `parallel([a: { }])`: Jenkins reads only `name: { }` arguments
    if c.name == "parallel" && (c.args.is_empty() || !all_named || c.body.is_some()) {
        v.push(at(
            c.node,
            "JenkinsArguments",
            "parallel in steps takes only branches with a name, as in parallel(a: { ... }, b: { ... }); wrap it in script { } to pass a map".into(),
        ));
        return;
    }
    let mut seen = HashSet::new();
    for &a in &c.args {
        let value = a.child_by_field_name("value").unwrap_or(a);
        if bare_placeholder(value, src) {
            v.push(placeholder(value));
        }
        if is_too_big(unparen(value), src) {
            v.push(too_big(unparen(value), src));
        }
        // with an argument without a name beside it, Jenkins doesn't look at the names
        if all_named && c.name != "script" && computed_argument_name(a) {
            v.push(computed_argument(a, src));
        }
        let Some(name) = argument_name(a, src) else {
            continue;
        };
        let msg = if !seen.insert(name) {
            format!("`{}` is given twice to `{}`", quoted(name), quoted(c.name))
        } else if c.name != "parallel" {
            continue;
        } else if name == "failFast" {
            if value.kind() == "boolean_literal" {
                continue;
            }
            "`failFast` takes true or false".into()
        } else if value.kind() != "closure" {
            format!("The branch `{}` of parallel needs a block", quoted(name))
        } else {
            continue;
        };
        v.push(at(a, "JenkinsArguments", msg));
    }
}

/// What the condition `name` of a `when` takes by name: those it needs, and the others
/// (the constructor and setters of its class in the plugin's `when/impl`).
fn condition_arguments(name: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    Some(match name {
        "branch" => (&[], &["pattern", "comparator", "glob"]),
        "tag" => (&[], &["pattern", "comparator"]),
        "changelog" => (&[], &["pattern"]),
        "changeset" => (&[], &["pattern", "comparator", "caseSensitive", "glob"]),
        "changeRequest" => (
            &[],
            &[
                "id",
                "target",
                "branch",
                "fork",
                "url",
                "title",
                "author",
                "authorDisplayName",
                "authorEmail",
                "comparator",
            ],
        ),
        "environment" => (&["name", "value"], &["ignoreCase"]),
        "equals" => (&["expected", "actual"], &[]),
        "triggeredBy" => (&[], &["cause", "detail"]),
        _ => return None,
    })
}

/// The arguments of the `when` condition `c`, when all are given by name.
fn when_arguments(src: &Source, c: &Call, v: &mut Vec<Violation>) {
    if c.name.starts_with("before") {
        if !matches!(c.args[..], [a] if unparen(a).kind() == "boolean_literal") {
            v.push(at(
                c.node,
                "JenkinsArguments",
                format!("`{}` takes true or false", c.name),
            ));
        }
        return;
    }
    let names: Option<Vec<&str>> = c.args.iter().map(|&a| argument_name(a, src)).collect();
    let (Some((needs, others)), Some(names)) = (condition_arguments(c.name), names) else {
        return;
    };
    if names.is_empty() {
        return;
    }
    for (n, &a) in names.iter().zip(&c.args) {
        if !needs.contains(n) && !others.contains(n) {
            v.push(at(
                a,
                "JenkinsArguments",
                format!(
                    "`{}` has no argument `{}`; it takes {}",
                    c.name,
                    quoted(n),
                    [needs, others].concat().join(", ")
                ),
            ));
        }
    }
    for n in needs.iter().filter(|n| !names.contains(n)) {
        v.push(at(
            c.node,
            "JenkinsArguments",
            format!("`{}` needs the argument `{n}`", c.name),
        ));
    }
}

/// Whether the statement `s` calls a method on something: `log.info('x')`, `log.info 'x'`.
fn on_an_object(s: Node, src: &Source) -> bool {
    let called = match s.kind() {
        "command_chain" => s.child_by_field_name("receiver"),
        "expression_statement" => s
            .named_child(0)
            .filter(|e| e.kind() == "method_invocation")
            .and_then(|e| e.child_by_field_name("function")),
        _ => None,
    };
    call(s, src).is_none_or(|c| c.name.contains('.'))
        && called.is_some_and(|f| {
            // `this.('echo') 'x'` is the step `echo`
            f.kind() == "field_access" && first_named(f).is_some_and(|o| text(o, src) != "this")
        })
}

fn when(src: &Source, body: Node, depth: usize, v: &mut Vec<Violation>) {
    if depth > MAX_DEPTH {
        return;
    }
    let all = statements(body, src);
    let flag = |s: &Node| call(*s, src).is_some_and(|c| c.name.starts_with("before"));
    if !all.is_empty() && all.iter().all(flag) {
        v.push(at(
            all[0],
            "JenkinsMissingSection",
            "This `when` has no condition, which Jenkins rejects; add one or remove it".into(),
        ));
    }
    for s in all {
        let Some(c) = call(s, src) else {
            v.push(at(
                s,
                "JenkinsStatementOutsideSection",
                format!(
                    "`{}` is not a when condition; put a Groovy test in expression {{ ... }}",
                    head(s, src)
                ),
            ));
            continue;
        };
        if WHEN.contains(&c.name) && !is_bare(&c) {
            when_arguments(src, &c, v);
        }
        if !WHEN.contains(&c.name) {
            v.push(at(
                s,
                "JenkinsUnknownWhenCondition",
                format!(
                    "`{}` is not a built-in when condition (built in: {}); use expression {{ ... }} for other tests",
                    quoted(c.name),
                    WHEN.join(", ")),
            ));
        } else if matches!(c.name, "allOf" | "anyOf" | "not") {
            // ModelValidatorImpl.validateElement(ModelASTWhenCondition)
            let n = c.body.map_or(0, |b| statements(b, src).len());
            let msg = if !c.args.is_empty() {
                format!(
                    "`{}` takes no arguments, only conditions in its block",
                    quoted(c.name)
                )
            } else if c.name == "not" && n != 1 {
                format!("`not` needs exactly one condition in its block, not {n}")
            } else if n == 0 {
                format!(
                    "`{}` needs at least one condition in its block",
                    quoted(c.name)
                )
            } else {
                String::new()
            };
            if !msg.is_empty() {
                v.push(at(s, "JenkinsWhenNesting", msg));
            }
            if let Some(b) = c.body {
                when(src, b, depth + 1, v);
            }
        } else if is_bare(&c) {
            v.push(at(
                s,
                "JenkinsUnknownWhenCondition",
                if c.name == "expression" {
                    "`expression` needs a block: expression { ... }".into()
                } else {
                    format!(
                        "`{n}` alone is only a name; write it as a call, `{n}()`",
                        n = c.name
                    )
                },
            ));
        } else if c.body.is_none() && c.name == "expression" {
            v.push(at(
                s,
                "JenkinsUnknownWhenCondition",
                "`expression` needs a block: expression { ... }".into(),
            ));
        } else if c.name == "expression" && c.body.is_some_and(|b| is_empty_block(b)) {
            v.push(at(
                s,
                "JenkinsMissingSection",
                "`expression { }` is empty, which Jenkins rejects; fill it in or remove it".into(),
            ));
        } else if c.body.is_some() && c.name != "expression" {
            v.push(at(
                s,
                "JenkinsWhenNesting",
                format!(
                    "`{}` takes no block of conditions; only allOf, anyOf and not nest (and expression takes code)",
                    quoted(c.name)),
            ));
        }
    }
}

fn options(src: &Source, c: &Call, in_stage: bool, v: &mut Vec<Violation>) {
    let Some(body) = c.body else { return };
    duplicate_names(src, body, "options", v);
    entries(src, body, "options", v);
    for s in statements(body, src) {
        let Some(o) = call(s, src) else { continue };
        let msg = match o.name {
            "parameters" | "triggers" | "pipelineTriggers" => format!(
                "`{}` doesn't go in options {{ }}; Declarative Pipeline has its own {} {{ }} section",
                quoted(o.name),
                if o.name == "parameters" {
                    "parameters"
                } else {
                    "triggers"
                }
            ),
            n if in_stage && PIPELINE_ONLY_OPTIONS.contains(&n) => format!(
                "`{n}` applies to the whole pipeline and is rejected in a stage's options; move it to the pipeline's options {{ }}"
            ),
            _ => continue,
        };
        v.push(at(s, "JenkinsMisplacedOption", msg));
    }
}

fn agent(src: &Source, c: &Call, v: &mut Vec<Violation>) {
    let msg = match (c.body, c.args.as_slice()) {
        (Some(_), [_, ..]) | (None, [_, _, ..]) => {
            "agent takes one value: agent any, agent none, or a block such as agent { label 'linux' }"
                .into()
        }
        (Some(b), []) => {
            let s = statements(b, src);
            match s.as_slice() {
                [] => {
                    "agent { } is empty; name one agent type, as in agent { label 'linux' }".into()
                }
                [one] if call(*one, src).is_none() => format!(
                    "`{}` is not an agent type; write agent {{ label '...' }}, agent {{ docker {{ ... }} }} and so on",
                    head(*one, src)
                ),
                [one] => match agent_type(src, *one) {
                    Some(msg) => msg,
                    None => return,
                },
                _ => "agent { } names more than one agent type; it takes exactly one".into(),
            }
        }
        (None, []) => {
            "agent needs a value: agent any, agent none, or a block such as agent { label 'linux' }"
                .into()
        }
        (None, [a]) if a.kind() == "identifier" => {
            let t = text(*a, src);
            if matches!(t, "any" | "none") {
                return;
            }
            format!(
                "`agent {t}` is not valid; only `any` and `none` stand alone, others take a block: agent {{ {t} ... }}",
                t = quoted(t)
            )
        }
        _ => return,
    };
    v.push(at(c.node, "JenkinsAgentForm", msg));
}

/// The options of the agent types built in (DockerPipeline, DockerPipelineFromDockerfile, Label).
fn agent_options(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "docker" => &[
            "image",
            "alwaysPull",
            "args",
            "containerPerStageRoot",
            "customWorkspace",
            "label",
            "registryCredentialsId",
            "registryUrl",
            "reuseNode",
        ],
        "dockerfile" => &[
            "additionalBuildArgs",
            "args",
            "containerPerStageRoot",
            "customWorkspace",
            "dir",
            "filename",
            "label",
            "registryCredentialsId",
            "registryUrl",
            "reuseNode",
        ],
        // Jenkins takes `label { }` for `node { }`
        "node" | "label" => &["label", "customWorkspace", "retries"],
        _ => return None,
    })
}

/// What is wrong with the number of values of `c`, an agent type or one of its options.
fn one_value(c: &Call) -> Option<String> {
    let named = c.args.iter().filter(|a| a.kind() == "named_argument");
    let named = named.count();
    // all the named ones are one map
    let n = c.args.len() - named + usize::from(named > 0) + usize::from(c.body.is_some());
    let name = quoted(c.name);
    match n {
        0 => Some(format!("`{name}` in agent {{ }} needs a value")),
        1 => None,
        _ => Some(format!("`{name}` in agent {{ }} takes one value, not {n}")),
    }
}

/// What is wrong with the agent type `s` of an `agent { }` (ModelParser.parseClosureMap).
fn agent_type(src: &Source, s: Node) -> Option<String> {
    let c = call(s, src)?;
    let need = match c.name {
        "docker" => "image",
        "node" | "label" => "label",
        _ => "",
    };
    let Some(b) = c.body else {
        return if c.args.is_empty() && !need.is_empty() {
            Some(format!(
                "`{n}` needs a value, as in agent {{ {n} '...' }}",
                n = if c.name == "node" { "label" } else { c.name }
            ))
        } else if is_bare(&c) && matches!(c.name, "any" | "none") {
            Some(format!("write `agent {n}`, without the block", n = c.name))
        } else {
            one_value(&c)
        };
    };
    let mut has = need.is_empty();
    for s in statements(b, src) {
        let Some(o) = call(s, src) else {
            // Jenkins reads only the method's name of `x.image('y')`
            if s.kind() == "command_chain"
                || s.kind() == "expression_statement"
                    && s.named_child(0)
                        .is_some_and(|e| e.kind() == "method_invocation")
            {
                has = true;
                continue;
            }
            return Some(format!(
                "`{}` doesn't go in {} {{ }}, which holds only its options",
                head(s, src),
                quoted(c.name)
            ));
        };
        has |= o.name == need;
        if let Some(msg) = one_value(&o) {
            return Some(msg);
        }
        if let Some(all) = agent_options(c.name).filter(|all| !all.contains(&o.name)) {
            return Some(format!(
                "`{}` is not an option of {}; it takes {}",
                quoted(o.name),
                c.name,
                all.join(", ")
            ));
        }
    }
    (!has).then(|| {
        format!(
            "agent {{ {} {{ }} }} has no `{need}`, which it requires",
            c.name
        )
    })
}

/// Each statement of `options`, `triggers` and `parameters` is a call.
fn entries(src: &Source, body: Node, what: &str, v: &mut Vec<Violation>) {
    for s in statements(body, src) {
        let msg = match call(s, src) {
            None => format!(
                "`{}` doesn't go in {what} {{ }}, which holds only calls",
                head(s, src)
            ),
            Some(c) if is_bare(&c) => format!(
                "`{n}` alone is only a name; write it as a call, `{n}()`",
                n = quoted(c.name)
            ),
            Some(c) if c.body.is_some() => {
                format!("`{}` takes no block in {what} {{ }}", quoted(c.name))
            }
            Some(c) => {
                call_arguments(src, &c.args, what, 0, v);
                continue;
            }
        };
        v.push(at(s, "JenkinsStatementOutsideSection", msg));
    }
}

/// An option or trigger given twice in one block (DuplicateOptionName, DuplicateTriggerName).
fn duplicate_names(src: &Source, body: Node, what: &str, v: &mut Vec<Violation>) {
    let mut seen = HashSet::new();
    for s in statements(body, src) {
        if let Some(c) = call(s, src)
            && !seen.insert(c.name)
        {
            v.push(at(
                s,
                "JenkinsDuplicateOption",
                format!(
                    "`{}` appears twice in this {what} {{ }}; Jenkins rejects a repeat",
                    quoted(c.name)
                ),
            ));
        }
    }
}

/// Each entry of `tools { }` is a tool type and one version (ModelParser.parseTools).
fn tools(src: &Source, body: Node, v: &mut Vec<Violation>) {
    for s in statements(body, src) {
        if call(s, src).is_some_and(|c| c.args.len() == 1 && c.body.is_none()) {
            continue;
        }
        v.push(at(
            s,
            "JenkinsToolVersion",
            format!(
                "`{}` is not a tool entry; tools {{ }} takes a tool type and one installation name, as in maven 'maven-3.9'",
                head(s, src)
            ),
        ));
    }
}

/// Each entry of `libraries { }` is a `lib` with one value (ModelParser.parseLibraries).
fn libraries(src: &Source, body: Node, v: &mut Vec<Violation>) {
    for s in statements(body, src) {
        if call(s, src).is_some_and(|c| {
            c.name == "lib"
                && c.body.is_none()
                && matches!(c.args[..], [a] if a.kind() != "named_argument")
        }) {
            continue;
        }
        v.push(at(
            s,
            "JenkinsStatementOutsideSection",
            format!(
                "`{}` is not a library; libraries {{ }} holds only entries such as lib('name@version')",
                head(s, src)
            ),
        ));
    }
}

/// The fields of a stage's `input { }` (ModelParser.parseInput, and MissingInputMessage).
const INPUT: &[&str] = &[
    "message",
    "id",
    "ok",
    "submitter",
    "submitterParameter",
    "parameters",
];

fn input(src: &Source, node: Node, body: Node, v: &mut Vec<Violation>) {
    let mut seen = HashSet::new();
    for s in statements(body, src) {
        let msg = match call(s, src) {
            None => format!("`{}` is not an input field", head(s, src)),
            Some(c) if !INPUT.contains(&c.name) => format!(
                "`{}` is not an input field; input takes {}",
                quoted(c.name),
                INPUT.join(", ")
            ),
            Some(c) if !seen.insert(c.name) => {
                format!("`{}` appears twice in input {{ }}", quoted(c.name))
            }
            Some(c) if c.args.len() + usize::from(c.body.is_some()) != 1 => {
                format!("input field `{}` takes exactly one value", quoted(c.name))
            }
            Some(_) => continue,
        };
        v.push(at(s, "JenkinsInputSection", msg));
    }
    if !seen.contains("message") {
        v.push(at(
            node,
            "JenkinsInputSection",
            "input { } has no `message`, which it requires".into(),
        ));
    }
}

/// What the validator takes as an environment variable or axis name
/// (Utils.validEnvIdentifier).
fn env_identifier(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Entries of `environment { }`: `KEY = value` with a valid, unique key, and a value that
/// is a literal, a string, a method call, or literals and strings joined with `+`
/// (ModelParser.parseEnvironment). A declaration of one variable with a value, `def KEY =
/// value` or `String KEY = value`, is one too: it is a DeclarationExpression, which is a
/// BinaryExpression with `=`, and ModelParser reads its variable as the key (#222). One of
/// several variables, `def A = 'a', B = 'b'`, is a declaration each (#287). Only the name and
/// the value are kept: the type and `final` have no effect.
fn environment(src: &Source, body: Node, v: &mut Vec<Violation>) {
    let mut seen = HashSet::new();
    for s in statements(body, src) {
        let a = s
            .named_child(0)
            .filter(|a| s.kind() == "expression_statement" && a.kind() == "assignment_expression")
            .filter(|a| {
                a.child_by_field_name("operator")
                    .is_some_and(|o| o.kind() == "=")
            });
        // Groovy reads `def A = 'a', B = 'b'` as two declarations
        let ds = if s.kind() == "local_variable_declaration" {
            variables(s)
        } else {
            vec![]
        };
        let entries: Vec<(Option<Node>, Option<Node>)> = match a {
            Some(a) => vec![(
                a.child_by_field_name("left"),
                a.child_by_field_name("right"),
            )],
            None if ds.is_empty() => vec![(None, None)],
            None => ds.into_iter().map(|(k, value)| (Some(k), value)).collect(),
        };
        for entry in entries {
            let (Some(key), Some(value)) = entry else {
                v.push(at(
                    s,
                    "JenkinsEnvironmentEntry",
                    format!(
                        "`{}` is not an environment entry; environment {{ }} takes only KEY = value lines",
                        head(s, src)
                    ),
                ));
                continue;
            };
            let k = text(key, src);
            let msg = if key.kind() != "identifier" || !env_identifier(k) {
                format!(
                    "`{k}` is not a valid environment variable name; use letters, digits and _, not starting with a digit",
                    k = quoted(k)
                )
            } else if !seen.insert(k) {
                format!(
                    "`{k}` is set twice in this environment {{ }}; Jenkins rejects a repeat",
                    k = quoted(k)
                )
            } else if bare_placeholder(value, src) {
                format!(
                    "`{w}` works only inside a string; write {k} = \"{w}\"",
                    w = head(value, src),
                    k = quoted(k)
                )
            } else if !env_value(value, src) {
                format!(
                    "The value of `{k}` must be a quoted string, a literal or a method call (`{}` is none of these); write \"${{...}}\" to use an expression",
                    head(value, src),
                    k = quoted(k)
                )
            } else if let Some(id) = credentials_id(value, src) {
                format!(
                    "credentials() takes the ID as a quoted string, not `{}`; write credentials('my-id') or credentials(\"${{ID}}\")",
                    head(id, src)
                )
            } else {
                continue;
            };
            v.push(at(s, "JenkinsEnvironmentEntry", msg));
        }
    }
}

/// Whether the declaration `d` is an entry of a declarative pipeline's `environment { }`, one
/// of the pipeline, a stage or a matrix. Jenkins reads `def KEY = 'a'` there as `KEY = 'a'`, so
/// it is no local variable. One in a closure inside is a variable.
pub(super) fn is_environment_entry(src: &str, tree: &Lazy, d: Node) -> bool {
    // the name a closure's call has, and what holds the call's statement
    let call = |closure: Node| {
        let mut c = tree.parent(closure)?;
        if c.kind() == "argument_list" {
            c = tree.parent(c)?;
        }
        let name = match c.kind() {
            "method_invocation" => c.child_by_field_name("function")?,
            "command_chain" => c.child_by_field_name("receiver")?,
            _ => return None,
        };
        let mut around = tree.parent(c)?;
        if around.kind() == "expression_statement" {
            around = tree.parent(around)?;
        }
        Some((text(name, src), around))
    };
    let section = tree
        .parent(d)
        .filter(|c| c.kind() == "closure")
        .and_then(call);
    section.is_some_and(|(name, around)| {
        name == "environment"
            && around.kind() == "closure"
            && (tree
                .parent(around)
                .is_some_and(|p| p.kind() == "pipeline_statement")
                || call(around).is_some_and(|(name, _)| matches!(name, "stage" | "matrix")))
    })
}

/// The argument of a `credentials(ID)` that is a name, where the validator wants a string.
fn credentials_id<'a>(value: Node<'a>, src: &Source) -> Option<Node<'a>> {
    let f = value
        .child_by_field_name("function")
        .filter(|_| value.kind() == "method_invocation")?;
    let id = only_named(value.child_by_field_name("arguments")?)?;
    (text(f, src) == "credentials" && matches!(id.kind(), "identifier" | "field_access"))
        .then_some(id)
}

fn env_value(n: Node, src: &Source) -> bool {
    let mut n = unparen(n);
    if matches!(
        n.kind(),
        "string_literal"
            | "number_literal"
            | "boolean_literal"
            | "null_literal"
            | "method_invocation"
            | "command_chain"
    ) {
        return true;
    }
    if n.kind() == "unary_expression" {
        // `-1`: whether Groovy reads it as a constant isn't certain, so it is let through; `-B`
        // is none
        return n
            .child_by_field_name("operand")
            .is_none_or(|o| !matches!(unparen(o).kind(), "identifier" | "field_access"));
    }
    // a `+` has a literal on the right, and on the left one or another `+` of them
    // (ModelParser.envValueForStringConcat)
    while n.kind() == "binary_expression" && operator(n) == "+" {
        let right = n.child_by_field_name("right");
        let Some(left) = n
            .child_by_field_name("left")
            .filter(|_| right.is_some_and(|r| env_literal(r, src)))
        else {
            return false;
        };
        n = unparen(left);
        if env_literal(n, src) {
            return true;
        }
    }
    false
}

/// A literal in a `+` of an environment value. Parentheses don't count (Groovy's AST has
/// none), and `-3` is the constant -3, as Groovy reads a negative number.
fn env_literal(n: Node, src: &Source) -> bool {
    let n = unparen(n);
    match n.kind() {
        "string_literal" | "number_literal" | "boolean_literal" | "null_literal" => true,
        "unary_expression" => {
            text(n, src).starts_with('-')
                && n.child_by_field_name("operand")
                    .is_some_and(|o| o.kind() == "number_literal")
        }
        _ => false,
    }
}

/// `axes` and `excludes` of a matrix (ModelParser.parseMatrix*, ModelValidatorImpl for
/// ModelASTAxisContainer, ModelASTAxis, ModelASTExcludes, ModelASTExclude).
fn matrix(src: &Source, secs: &[Call], v: &mut Vec<Violation>) {
    let mut push = |n: Node, m: String| v.push(at(n, "JenkinsMatrixAxes", m));
    for sec in secs
        .iter()
        .filter(|s| matches!(s.name, "axes" | "excludes"))
    {
        let Some(body) = sec.body else { continue };
        let item = if sec.name == "axes" {
            "axis"
        } else {
            "exclude"
        };
        let items: Vec<Call> = statements(body, src)
            .into_iter()
            .filter_map(|s| {
                let c = call(s, src).filter(|c| c.name == item && c.body.is_some());
                if c.is_none() {
                    push(
                        s,
                        format!(
                            "`{}` is not an {item} block; {} {{ }} holds only {item} {{ }} blocks",
                            head(s, src),
                            sec.name
                        ),
                    );
                }
                c
            })
            .collect();
        if items.is_empty() {
            push(sec.node, format!("{} {{ }} has no {item}", sec.name));
        }
        // the axes of `axes`, or of each `exclude`
        let groups: Vec<Vec<Call>> = if sec.name == "axes" {
            vec![items]
        } else {
            items
                .into_iter()
                .filter_map(|e| {
                    let b = e.body?;
                    let axes: Vec<Call> = statements(b, src)
                        .into_iter()
                        .filter_map(|s| {
                            let c = call(s, src).filter(|c| c.name == "axis" && c.body.is_some());
                            if c.is_none() {
                                push(
                                    s,
                                    format!("`{}` is not an axis block; exclude {{ }} holds only axis {{ }} blocks", head(s, src)),
                                );
                            }
                            c
                        })
                        .collect();
                    if axes.is_empty() {
                        push(e.node, "exclude { } has no axis".into());
                    }
                    Some(axes)
                })
                .collect()
        };
        for axes in groups {
            let mut names = HashSet::new();
            for a in axes {
                axis(src, &a, sec.name == "excludes", &mut names, &mut push);
            }
        }
    }
}

fn axis<'a>(
    src: &'a Source<'a>,
    a: &Call<'a>,
    exclude: bool,
    names: &mut HashSet<String>,
    push: &mut impl FnMut(Node, String),
) {
    let Some(body) = a.body else { return };
    let keys: &[&str] = if exclude {
        &["name", "values", "notValues"]
    } else {
        &["name", "values"]
    };
    let mut seen = HashSet::new();
    let mut values = HashSet::new();
    for s in statements(body, src) {
        let Some(c) = call(s, src).filter(|c| keys.contains(&c.name)) else {
            push(
                s,
                format!(
                    "`{}` is not part of an axis; an axis takes {}",
                    head(s, src),
                    keys.join(", ")
                ),
            );
            continue;
        };
        if !seen.insert(c.name) {
            push(
                s,
                format!("`{}` appears twice in this axis", quoted(c.name)),
            );
            continue;
        }
        if c.name == "name" {
            let lit = c
                .args
                .first()
                // a bare word is the name as a string (`name compiler`)
                .filter(|a| {
                    c.args.len() == 1 && matches!(a.kind(), "string_literal" | "identifier")
                })
                .and_then(|a| constant_value(*a, src));
            match lit {
                None => push(
                    s,
                    "An axis name must be one plain string, as in name 'OS'".into(),
                ),
                Some(n) if !exclude && !env_identifier(&n) => push(
                    s,
                    format!(
                        "Axis name '{n}' is not a valid variable name; use letters, digits and _, not starting with a digit",
                        n = quoted(&n)
                    ),
                ),
                // the validator reports a repeat only in the axes of one block
                Some(n) if !names.insert(n.clone()) => {
                    push(s, format!("Axis name '{n}' is used twice", n = quoted(&n)))
                }
                Some(_) => {}
            }
        } else {
            if c.args.is_empty() {
                push(s, format!("`{}` lists no values", c.name));
            }
            // an exclude's values aren't validated beyond parsing
            for &x in c.args.iter().filter(|_| !exclude) {
                match constant_value(x, src).filter(|_| x.kind() != "identifier") {
                    None => push(
                        x,
                        format!(
                            "Axis value `{}` must be a plain string or number, not an expression or interpolated string",
                            head(x, src)
                        ),
                    ),
                    Some(val) if !values.insert((x.kind() == "string_literal", val.clone())) => {
                        push(
                            x,
                            format!("Axis value '{val}' is listed twice", val = quoted(&val)),
                        )
                    }
                    Some(_) => {}
                }
            }
        }
    }
    if seen.contains("values") && seen.contains("notValues") {
        push(
            a.node,
            "An exclude axis takes values or notValues, not both".into(),
        );
    }
    if !exclude {
        for need in ["name", "values"] {
            if !seen.contains(need) {
                push(
                    a.node,
                    format!("This axis has no `{need}`, which it requires"),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::lint_file;
    use std::path::Path;

    fn rules(src: &str) -> Vec<(&'static str, usize)> {
        lint_file(Path::new("Jenkinsfile"), src)
            .expect("parses")
            .into_iter()
            .filter(|v| v.rule.starts_with("Jenkins"))
            .map(|v| (v.rule, v.line))
            .collect()
    }

    /// A pipeline with `body` as the steps of one stage, starting on line 6.
    fn in_steps(body: &str) -> String {
        format!(
            "pipeline {{\n agent any\n stages {{\n  stage('a') {{\n   steps {{\n{body}\n   }}\n  }}\n }}\n}}\n"
        )
    }

    const VALID: &str = "pipeline {
    agent { docker { image 'gradle:8' } }
    options { timeout(time: 1, unit: 'HOURS'); timestamps() }
    parameters { string(name: 'X', defaultValue: '') }
    environment { A = 'b' }
    stages {
        stage('Build') {
            when { allOf { branch 'main'; not { buildingTag() } }; beforeAgent true }
            options { skipDefaultCheckout true; retry(2) }
            steps {
                sh 'make'
                dir('sub') { sh './gradlew build' }
                script {
                    if (params.X) { def y = 1 }
                }
            }
            post { failure { echo 'failed' } }
        }
        stage(Test) {
            parallel {
                stage('unit') { agent none; steps { echo 'u' } }
                stage('it') { steps { echo 'i' } }
            }
        }
        stage('Matrix') {
            matrix {
                axes { axis { name 'OS'; values 'linux', 'mac' } }
                stages { stage('m') { steps { echo 'm' } } }
            }
        }
        stage('Nested') { stages { stage('n') { steps { parallel(a: { echo 'a' }, b: { echo 'b' }) } } } }
    }
    post { always { echo 'done' }; notBuilt { echo 'x' } }
}
";

    #[test]
    fn objects_and_names_outside_script() {
        for step in [
            "log.info 'x'",
            "log.info('x')",
            "a.b.c()",
            "return",
            "throw e",
            "assert x",
        ] {
            assert_eq!(
                rules(&in_steps(step)),
                [("JenkinsScriptRequired", 6)],
                "{step}"
            );
            assert_eq!(
                rules(&in_steps(&format!("script {{ {step} }}"))),
                [],
                "{step}"
            );
        }
        assert_eq!(
            rules(&in_steps(
                "this.echo('x')\nthis.('echo') 'x'\necho env.A\nsh(x.y())"
            )),
            []
        );
        let env = |value: &str| {
            rules(&format!(
                "pipeline {{\n agent any\n environment {{ A = {value} }}\n stages {{ stage('a') {{ steps {{ echo 'x' }} }} }}\n}}\n"
            ))
        };
        assert_eq!(env("credentials(ID)"), [("JenkinsEnvironmentEntry", 3)]);
        assert_eq!(env("credentials('id')"), []);
        assert_eq!(env("credentials(\"${ID}\")"), []);
        assert_eq!(env("sh(script: x, returnStdout: true)"), []);
    }

    /// Each is an error to the validator of a Jenkins controller.
    #[test]
    fn arguments_jenkins_rejects() {
        for step in [
            "echo \"x\" y",
            "echo('x') y",
            "a b c",
            "a b c d",
            "sh \"find -name \"${n}\" | egrep .\"",
            "sh 'a 'b' c'",
            "a[0] 'x'",
            "dir('x') { sh 'y' } echo 'z'",
            "echo(message: 'a', message: 'b')",
            "echo message: 'a', 'message': 'b'",
            "git(url: 'u', branch: ${BRANCH})",
            "echo ${FOO}",
            "${FOO}",
            "parallel(a: { echo 'a' }, failFast: 'yes')",
            "parallel a: { echo 'a' }, b: 'b'",
            "parallel a: { echo 'a' }, b: c",
        ] {
            assert_eq!(rules(&in_steps(step)), [("JenkinsArguments", 6)], "{step}");
        }
        for step in [
            "echo 'a'; echo 'b'",
            "echo 'a' ; echo 'b' // c",
            "echo 'a' /* c */",
            "echo pwd",
            "echo pwd\necho pwd",
            "sh '''a 'b' c'''",
            "sh \"a ${b} c\"",
            "parallel(a: { echo 'a' }, failFast: true)",
        ] {
            assert_eq!(rules(&in_steps(step)), [], "{step}");
        }
        let stage = |inner: &str| {
            rules(&format!(
                "pipeline {{\n agent any\n stages {{\n  stage('a') {{\n{inner}\n  }}\n }}\n}}\n"
            ))
        };
        let when = |c: &str| stage(&format!("when {{ {c} }}\nsteps {{ echo 'x' }}"));
        for c in [
            "beforeAgent 'true'; branch 'main'",
            "environment name: 'A'",
            "branch patern: 'a'",
            "equals expected: 1",
            "not { tag(patern: 'a') }",
        ] {
            assert_eq!(when(c), [("JenkinsArguments", 5)], "{c}");
        }
        for c in [
            "beforeAgent true; branch 'main'",
            "beforeAgent(false); branch pattern: 'a', comparator: 'REGEXP'",
            "environment name: 'A', value: 'b', ignoreCase: true",
            "equals expected: 1, actual: x",
            "changeRequest()",
            "changeRequest target: 'main'",
            "triggeredBy cause: 'UserIdCause', detail: 'x'",
            "triggeredBy 'TimerTrigger'",
        ] {
            assert_eq!(when(c), [], "{c}");
        }
        let fan = "parallel { stage('b') { steps { echo 'x' } } }";
        assert_eq!(
            stage(&format!("failFast 'yes'\n{fan}")),
            [("JenkinsArguments", 5)]
        );
        assert_eq!(stage(&format!("failFast true\n{fan}")), []);
        assert_eq!(
            rules(
                "pipeline {\n agent any\n environment { A = ${B} }\n stages { stage('a') { steps { echo 'x' } } }\n}\n"
            ),
            [("JenkinsEnvironmentEntry", 3)]
        );
    }

    /// Each is an error to the validator of a Jenkins controller, or one of its parser
    /// (ModelParser.groovy).
    #[test]
    fn more_arguments_jenkins_rejects() {
        for (step, rule) in [
            ("parallel branches", "JenkinsArguments"),
            ("parallel('a', 'b')", "JenkinsArguments"),
            ("parallel([a: { echo 'x' }])", "JenkinsArguments"),
            (
                "parallel(a: { echo 'x' }, { echo 'y' })",
                "JenkinsArguments",
            ),
            ("parallel((params.A): { echo 'x' })", "JenkinsArguments"),
            ("parallel(\"${a}\": { echo 'x' })", "JenkinsArguments"),
            ("echo((params.A): 'x')", "JenkinsArguments"),
            ("sleep 9223372036854775808", "JenkinsArguments"),
            ("sleep((99999999999999999999))", "JenkinsArguments"),
            (
                "sleep time: 99_999_999_999_999_999_999g",
                "JenkinsArguments",
            ),
            ("\"${name}\" 'x'", "JenkinsScriptRequired"),
            ("\"${name}\"('x')", "JenkinsScriptRequired"),
            ("this.(\"${name}\") 'x'", "JenkinsScriptRequired"),
            ("script { }", "JenkinsMissingSection"),
            ("script { /* later */ }", "JenkinsMissingSection"),
        ] {
            assert_eq!(rules(&in_steps(step)), [(rule, 6)], "{step}");
        }
        for step in [
            "parallel(('a'): { echo 'a' }, (b): { echo 'b' }, \"c\": { echo 'c' }, ('failFast'): true)",
            "script { parallel branches }",
            "sleep 9223372036854775807",
            "sleep 1e30",
            "sleep 0x7FFFFFFFFFFFFFFF",
            "sleep(-5)",
            "'echo' 'x'",
            "this.('echo') 'x'",
            "dir('x') { }",
            "script { \"${name}\"('x') }",
            "echo utils.node('x')",
        ] {
            assert_eq!(rules(&in_steps(step)), [], "{step}");
        }
        let section = |s: &str| {
            rules(&format!(
                "pipeline {{\n agent any\n {s}\n stages {{ stage('a') {{ steps {{ echo 'x' }} }} }}\n}}\n"
            ))
        };
        let (args, outside) = ("JenkinsArguments", "JenkinsStatementOutsideSection");
        for (s, rule) in [
            (
                "options { timeout(time: config.get('t'), unit: 'HOURS') }",
                args,
            ),
            ("options { timeout(time: 1, (params.UNIT): 'HOURS') }", args),
            ("options { timeout(time: 1, unit: { 'HOURS' }) }", args),
            ("options { timeout(time: ${T}, unit: 'HOURS') }", args),
            ("options { timeout(time: stage('x'), unit: 'HOURS') }", args),
            (
                "options { buildDiscarder(logRotator(numToKeepStr: node('x'))) }",
                args,
            ),
            ("options { buildDiscarder(properties([])) }", args),
            ("options { buildDiscarder(parallel(a: 1)) }", args),
            (
                "parameters { choice(name: 'E', choices: ['a', 'b'].join('\\n')) }",
                args,
            ),
            ("triggers { cron(c.nightly()) }", args),
            ("options { timestamps { echo 'x' } }", outside),
            ("libraries { library 'b' }", outside),
            ("libraries { lib }", outside),
            ("libraries { def x = 1 }", outside),
            ("libraries { lib('a', 'b') }", outside),
            ("environment { A = -B }", "JenkinsEnvironmentEntry"),
        ] {
            assert_eq!(section(s), [(rule, 3)], "{s}");
        }
        for s in [
            "options { timeout(time: config.t, unit: \"${u.get()}\") }",
            "options { buildDiscarder(logRotator(numToKeepStr: '5')); retry(n as int) }",
            "parameters { choice(name: 'E', choices: ['a', b.c()]) }",
            "triggers { cron(env.BRANCH_NAME == 'main' ? 'H 2 * * *' : '') }",
            "libraries { lib('a@1'); lib \"b@${v}\" }",
            "environment { A = -1 }",
        ] {
            assert_eq!(section(s), [], "{s}");
        }
        let agent = |a: &str| {
            rules(&format!(
                "pipeline {{\n agent {{ {a} }}\n stages {{ stage('a') {{ steps {{ echo 'x' }} }} }}\n}}\n"
            ))
        };
        for a in [
            "docker { image 'x'; pull true }",
            "dockerfile { filename 'x'; pull true }",
            "node { label 'x'; pull true }",
            "node { label 'x'; def y = 1 }",
            "docker { image }",
            "docker { image 'a', 'b' }",
            "label 'a', 'b'",
            "any",
        ] {
            assert_eq!(agent(a), [("JenkinsAgentForm", 2)], "{a}");
        }
        for a in [
            "docker { image 'x'; args '-v'; reuseNode true; alwaysPull true }",
            "dockerfile { dir 'x'; additionalBuildArgs \"--pull ${x}\" }",
            "node { label 'x'; retries 2; customWorkspace '/w' }",
            "label { label 'x'; customWorkspace '/w' }",
            "kubernetes { yaml 'a: b'; containerTemplate { name 'x' } }",
            "ecs { inheritFrom 'x' }",
            "docker image: 'x', label: 'y'",
        ] {
            assert_eq!(agent(a), [], "{a}");
        }
        let when = |c: &str| {
            rules(&format!(
                "pipeline {{\n agent any\n stages {{\n  stage('a') {{\n   when {{ {c} }}\n   steps {{ echo 'x' }}\n  }}\n }}\n}}\n"
            ))
        };
        assert_eq!(when("expression { }"), [("JenkinsMissingSection", 5)]);
        assert_eq!(when("expression { true }"), []);
        let one = "pipeline {\n agent any\n stages { stage('a') { steps { echo 'x' } } }\n}\n";
        assert_eq!(
            rules(&format!("node {{ timestamps {{\n{one}}} }}\n")),
            [("JenkinsUnknownSection", 2)]
        );
        // Jenkins finds the one at the top level first
        assert_eq!(rules(&format!("lib {{\n{one}}}\n{one}")), []);
    }

    /// Each is an error to the validator of a Jenkins controller.
    #[test]
    fn sections_of_the_wrong_shape() {
        let with = |section: &str, stage: &str| {
            rules(&format!(
                "pipeline {{\n agent any\n{section}\n stages {{\n  stage('a') {{\n{stage}\n  }}\n }}\n}}\n"
            ))
        };
        let ok = "steps { echo 'x' }";
        for section in [
            "environment",
            "tools",
            "options",
            "post",
            "triggers",
            "parameters",
        ] {
            let missing = vec![("JenkinsMissingSection", 3)];
            assert_eq!(with(&format!("{section} 'x'"), ok), missing, "{section}");
            assert_eq!(with(&format!("{section} {{ }}"), ok), missing, "{section}");
        }
        for (section, rule) in [
            ("post { always { } }", "JenkinsMissingSection"),
            ("post { always 'x' }", "JenkinsMissingSection"),
            ("options { timestamps }", "JenkinsStatementOutsideSection"),
            ("options { def x = 1 }", "JenkinsStatementOutsideSection"),
            ("triggers { pollSCM }", "JenkinsStatementOutsideSection"),
            ("parameters { string }", "JenkinsStatementOutsideSection"),
        ] {
            assert_eq!(with(section, ok), [(rule, 3)], "{section}");
        }
        for (stage, rule) in [
            ("steps 'x'", "JenkinsMissingSection"),
            ("stages 'x'", "JenkinsMissingSection"),
            ("parallel 'x'", "JenkinsMissingSection"),
            ("matrix 'x'", "JenkinsMissingSection"),
            ("when 'x'; steps { echo 'x' }", "JenkinsMissingSection"),
            ("input 'Go?'; steps { echo 'x' }", "JenkinsMissingSection"),
            (
                "when { beforeAgent true }; steps { echo 'x' }",
                "JenkinsMissingSection",
            ),
            (
                "when { buildingTag }; steps { echo 'x' }",
                "JenkinsUnknownWhenCondition",
            ),
            (
                "when { expression 'x' }; steps { echo 'x' }",
                "JenkinsUnknownWhenCondition",
            ),
            ("steps { script 'x' }", "JenkinsMissingSection"),
            ("steps { pipeline { agent any } }", "JenkinsUnknownSection"),
            ("agent { label }; steps { echo 'x' }", "JenkinsAgentForm"),
            (
                "agent { docker { label 'x' } }; steps { echo 'x' }",
                "JenkinsAgentForm",
            ),
            (
                "agent { node { customWorkspace '/w' } }; steps { echo 'x' }",
                "JenkinsAgentForm",
            ),
            (
                "agent('x') { label 'y' }; steps { echo 'x' }",
                "JenkinsAgentForm",
            ),
        ] {
            assert_eq!(with("", stage), [(rule, 6)], "{stage}");
        }
        for stage in [
            "agent { docker 'x' }; steps { echo 'x' }",
            "agent { docker { image 'x'; label 'y' } }; steps { script { f() } }",
            "agent { node { label 'x' } }; when { buildingTag(); beforeAgent true }; steps { echo 'x' }",
            "agent { dockerfile true }; steps { echo 'x' }",
        ] {
            assert_eq!(
                with("options { timestamps(); retry 2 }", stage),
                [],
                "{stage}"
            );
        }
        let one = "pipeline {\n agent any\n stages { stage('a') { steps { echo 'x' } } }\n}\n";
        assert_eq!(rules(&one.repeat(2)), [("JenkinsConflictingSections", 5)]);
        let node = format!("node {{\n{one}}}\n");
        assert_eq!(rules(&node), [("JenkinsUnknownSection", 2)]);
        assert_eq!(
            rules(
                "pipeline {\n agent any, none\n stages {\n  stage('a')\n  stage('b', 'c') { steps { echo 'x' } }\n }\n}\n"
            ),
            [
                ("JenkinsAgentForm", 2),
                ("JenkinsMissingSection", 4),
                ("JenkinsStageName", 5)
            ]
        );
    }

    #[test]
    fn valid_pipeline_is_clean() {
        assert_eq!(rules(VALID), vec![]);
        // as the first statement of any file, after comments and imports
        let src = format!("// header\nimport a.B\n{VALID}");
        let v = lint_file(Path::new("ci.groovy"), &src).unwrap();
        assert!(v.iter().all(|v| !v.rule.starts_with("Jenkins")), "{v:?}");
    }

    #[test]
    fn forms_jenkins_accepts() {
        // #287: each of these passes the Declarative Pipeline validator
        let src = "pipeline {
    this.agent any
    this.options { this.timeout(time: 1, unit: 'HOURS') }
    environment {
        P = ('p') + \"${Q}\"
        N = 'n' + -3
        def A = 'a', B = 'b'
    }
    stages {
        this.stage(('Build')) {
            this.steps { echo 'x' }
        }
        stage('M') {
            matrix {
                axes { axis { name os; values 'linux', 'mac' } }
                stages { stage('m') { steps { echo 'm' } } }
            }
        }
    }
}
";
        assert_eq!(rules(src), vec![]);
        // and these don't
        let bad = "pipeline {
    agent any
    environment {
        P = ('p') + Q
        N = 'n' + -Q
        def A = 'a', B = b
    }
    stages {
        stage(('a' + 'b')) { steps { echo 'x' } }
    }
}
";
        assert_eq!(
            rules(bad),
            vec![
                ("JenkinsEnvironmentEntry", 4),
                ("JenkinsEnvironmentEntry", 5),
                ("JenkinsEnvironmentEntry", 6),
                ("JenkinsStageName", 9),
            ]
        );
    }

    #[test]
    fn only_declarative_pipelines_are_checked() {
        let bad = "pipeline {\n stages { }\n}\n";
        // a scripted pipeline, or a pipeline that isn't the first statement of a .groovy file
        for (name, src) in [
            (
                "Jenkinsfile",
                "node {\n stage('x') { sh 'make' }\n}\n".to_string(),
            ),
            ("x.groovy", format!("def x = 1\n{bad}")),
            // a groovy script is Groovy, not a pipeline by its name
            ("tool", format!("#!/usr/bin/env groovy\ndef x = 1\n{bad}")),
        ] {
            let v = lint_file(Path::new(name), &src).unwrap();
            assert!(v.iter().all(|v| !v.rule.starts_with("Jenkins")), "{name}");
        }
        for name in [
            "Jenkinsfile",
            "Jenkinsfile.release",
            "Jenkinsfile_k8s",
            "Jenkinsfile-release",
            "rstan-Jenkinsfile",
            "ci_Jenkinsfile",
            "deploy.jenkinsfile",
            "test.jenkins",
        ] {
            let src = format!("def x = 1\n{bad}");
            let v = lint_file(Path::new(name), &src).unwrap();
            assert!(
                v.iter().any(|v| v.rule == "JenkinsMissingSection"),
                "{name}"
            );
        }
    }

    #[test]
    fn shared_library_steps() {
        let bad = "pipeline {\n stages { }\n }";
        let jenkins = |name: &str, src: &str| -> Vec<(&'static str, usize)> {
            lint_file(Path::new(name), src)
                .expect("parses")
                .into_iter()
                .filter(|v| v.rule.starts_with("Jenkins"))
                .map(|v| (v.rule, v.line))
                .collect()
        };
        // statements before the pipeline, a typed parameter, positions in the file
        let step = format!(
            "import a.B\n\ndef call(Map config) {{\n def x = config.x\n {bad}\n}}\n\ndef call() {{ {bad} }}\n"
        );
        let missing = vec![
            ("JenkinsMissingSection", 5),
            ("JenkinsMissingSection", 6),
            ("JenkinsMissingSection", 10),
            ("JenkinsMissingSection", 11),
        ];
        assert_eq!(jenkins("vars/build.groovy", &step), missing);
        assert_eq!(jenkins("lib/vars/build.groovy", &step), missing);
        // valid, with the closure-config preamble steps use
        let valid = format!(
            "def call(body) {{\n def config = [:]\n body.resolveStrategy = Closure.DELEGATE_FIRST\n body.delegate = config\n body()\n{VALID}}}\n"
        );
        assert_eq!(jenkins("vars/build.groovy", &valid), vec![]);
        // nested `if`s: checked 3 deep, not 300 deep, and no stack overflow
        for (n, found) in [(3, 2), (300, 0)] {
            let src = format!(
                "def call(c) {{\n{}{bad}{}\n}}\n",
                "if (c) { ".repeat(n),
                " }".repeat(n)
            );
            assert_eq!(jenkins("vars/build.groovy", &src).len(), found, "{n}");
        }
        // each branch of an `if` that picks a pipeline, not the condition
        let branches = format!(
            "def call(String type) {{\n if (type == 'a') {{\n {bad}\n }} else if ({{ -> pipeline {{ }} }}) {{\n {bad}\n }} else {{ {bad} }}\n}}\n"
        );
        assert_eq!(
            jenkins("vars/build.groovy", &branches)
                .iter()
                .map(|r| r.1)
                .collect::<Vec<_>>(),
            vec![3, 4, 7, 8, 10, 11]
        );
        for (name, src) in [
            // not a step: not directly in vars, not .groovy
            ("src/build.groovy", step.clone()),
            ("vars/sub/build.groovy", step.clone()),
            ("vars/build.txt", step.clone()),
            (
                "vars/build.groovy",
                "def call() {\n pipeline { } | x\n}\n".into(),
            ),
            (
                "vars/build.groovy",
                "def call() {\n pipeline() { stages { } }\n}\n".into(),
            ),
            // not `call`; in a closure, loop or `try` in its body
            ("vars/build.groovy", format!("def run() {{ {bad} }}\n")),
            (
                "vars/build.groovy",
                format!("def call(c) {{\n for (x in c) {{ {bad} }}\n}}\n"),
            ),
            (
                "vars/build.groovy",
                format!("def call(c) {{\n try {{ {bad} }} finally {{ }}\n}}\n"),
            ),
            (
                "vars/build.groovy",
                format!("def call() {{\n node {{ {bad} }}\n}}\n"),
            ),
            (
                "vars/build.groovy",
                format!("class A {{\n def call() {{ {bad} }}\n}}\n"),
            ),
        ] {
            assert_eq!(jenkins(name, &src), vec![], "{name}: {src}");
        }
    }

    #[test]
    fn missing_sections() {
        assert_eq!(
            rules("pipeline {\n stages {\n }\n}\n"),
            vec![("JenkinsMissingSection", 1), ("JenkinsMissingSection", 2)]
        );
        assert_eq!(
            rules(
                "pipeline {\n agent any\n stages {\n  stage('a') {\n   agent any\n  }\n  stage('b') { steps { } }\n }\n}\n"
            ),
            vec![("JenkinsMissingSection", 4), ("JenkinsMissingSection", 7)]
        );
        assert_eq!(
            rules("pipeline {\n agent any\n}\n"),
            vec![("JenkinsMissingSection", 1)]
        );
    }

    #[test]
    fn conflicting_sections() {
        assert_eq!(
            rules(
                "pipeline {\n agent any\n agent none\n stages {\n  stage('a') {\n   steps { echo 'a' }\n   stages { stage('b') { steps { echo 'b' } } }\n  }\n }\n}\n"
            ),
            vec![
                ("JenkinsConflictingSections", 3),
                ("JenkinsConflictingSections", 7)
            ]
        );
    }

    #[test]
    fn unknown_and_misplaced_sections() {
        let src = "pipeline {\n agent any\n properties { }\n steps { echo 'x' }\n stages {\n  stage('a') {\n   parameters { string(name: 'x') }\n   steps { echo 'a' }\n  }\n  echo 'b'\n }\n post { sucess { echo 'c' } }\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("JenkinsUnknownSection", 3),
                ("JenkinsUnknownSection", 4),
                ("JenkinsUnknownSection", 7),
                ("JenkinsUnknownSection", 10),
                ("JenkinsUnknownSection", 12),
            ]
        );
        // steps the validator blocks inside steps
        assert_eq!(
            rules(&in_steps(
                "stage('x') { }\nproperties([])\necho 'a'\nparallel(a: { echo 'a' })"
            )),
            vec![
                ("JenkinsUnknownSection", 6),
                ("JenkinsUnknownSection", 7),
                ("JenkinsUnknownSection", 9)
            ]
        );
        // `parallel` as the only step is allowed
        assert_eq!(rules(&in_steps("parallel(a: { echo 'a' })")), vec![]);
    }

    #[test]
    fn statements_outside_sections() {
        let src = "pipeline {\n agent any\n def x = 1\n stages {\n  x = 2\n  stage('a') {\n   if (x) { }\n   steps { echo 'a' }\n  }\n }\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("JenkinsStatementOutsideSection", 3),
                ("JenkinsStatementOutsideSection", 5),
                ("JenkinsStatementOutsideSection", 7),
            ]
        );
    }

    #[test]
    fn code_in_steps_needs_script() {
        let src = in_steps(
            "if (a) { echo 'a' }\nfor (x in xs) { echo x }\ndef y = 1\ncurrentBuild.result = 'FAILURE'\ntry { echo 'a' } finally { echo 'b' }\ndir('d') { while (true) { } }\nscript { if (a) { def z = 2 } }",
        );
        assert_eq!(
            rules(&src),
            vec![
                ("JenkinsScriptRequired", 6),
                ("JenkinsScriptRequired", 7),
                ("JenkinsScriptRequired", 8),
                ("JenkinsScriptRequired", 9),
                ("JenkinsScriptRequired", 10),
                ("JenkinsScriptRequired", 11),
            ]
        );
    }

    #[test]
    fn when_conditions() {
        let src = "pipeline {\n agent any\n stages {\n  stage('a') {\n   when {\n    anyOf { branch 'main'; onBranch 'x' }\n    isRestartedRun()\n   }\n   steps { echo 'a' }\n  }\n }\n}\n";
        assert_eq!(rules(src), vec![("JenkinsUnknownWhenCondition", 6)]);
    }

    #[test]
    fn misplaced_options() {
        let src = "pipeline {\n agent any\n options {\n  buildDiscarder(logRotator(numToKeepStr: '5'))\n  parameters([string(name: 'x')])\n }\n stages {\n  stage('a') {\n   options { disableConcurrentBuilds(); timeout(5); checkoutToSubdirectory('x') }\n   steps { echo 'a' }\n  }\n }\n}\n";
        assert_eq!(
            rules(src),
            vec![("JenkinsMisplacedOption", 5), ("JenkinsMisplacedOption", 9)]
        );
    }

    #[test]
    fn stage_names() {
        let src = "pipeline {\n agent any\n stages {\n  stage('a') { steps { echo 1 } }\n  stage(\"a\") { steps { echo 1 } }\n  stage(\"b ${x}\") { steps { echo 1 } }\n  stage { steps { echo 1 } }\n  stage(name: 'c') { steps { echo 1 } }\n  stage('d') { parallel { stage('e') { steps { echo 1 } }\n stage('e') { steps { echo 1 } } } }\n }\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("JenkinsDuplicateStageName", 5),
                ("JenkinsStageName", 6),
                ("JenkinsStageName", 7),
                ("JenkinsStageName", 8),
                ("JenkinsDuplicateStageName", 10),
            ]
        );
    }

    #[test]
    fn agent_forms() {
        let src = "pipeline {\n agent anything\n stages {\n  stage('a') {\n   agent { }\n   steps { echo 1 }\n  }\n  stage('b') {\n   agent { label 'x'; docker 'y' }\n   steps { echo 1 }\n  }\n  stage('c') {\n   agent\n   steps { echo 1 }\n  }\n  stage('d') {\n   agent { kubernetes { yaml 'x' } }\n   steps { echo 1 }\n  }\n }\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("JenkinsAgentForm", 2),
                ("JenkinsAgentForm", 5),
                ("JenkinsAgentForm", 9),
                ("JenkinsAgentForm", 13),
            ]
        );
    }

    /// A pipeline with `body` as its stages, starting on line 4.
    fn in_stages(body: &str) -> String {
        format!("pipeline {{\n agent none\n stages {{\n{body}\n }}\n}}\n")
    }

    #[test]
    fn parallel_nesting() {
        // the plugin's errors/parallelStagesDeepNesting, matrixStagesAgentTools and
        // parallelStagesGroupsDeepNesting
        let src = in_stages(
            "stage('a') {\n parallel {\n  stage('b') {\n   parallel { stage('c') { steps { echo 1 } } }\n  }\n }\n}\nstage('d') {\n agent any\n tools { maven 'm' }\n matrix {\n  axes { axis { name 'X'; values 'a' } }\n  stages { stage('e') { stages { stage('f') { matrix {\n   axes { axis { name 'Y'; values 'b' } }\n   stages { stage('g') { steps { echo 1 } } }\n  } } } } }\n }\n}",
        );
        assert_eq!(
            rules(&src),
            vec![
                ("JenkinsParallelNesting", 7),
                ("JenkinsParallelNesting", 12),
                ("JenkinsParallelNesting", 13),
                ("JenkinsParallelNesting", 16),
            ]
        );
        // one level, agent in the branches, and stages in stages are fine
        let src = in_stages(
            "stage('a') {\n parallel {\n  stage('b') { agent any; stages { stage('c') { steps { echo 1 } } } }\n }\n}\nstage('d') { agent any; stages { stage('e') { parallel { stage('f') { steps { echo 1 } } } } } }",
        );
        assert_eq!(rules(&src), vec![]);
    }

    #[test]
    fn when_nesting() {
        let when = |w: &str| {
            in_stages(&format!(
                "stage('a') {{\n when {{\n{w}\n }}\n steps {{ echo 1 }}\n}}"
            ))
        };
        // errors/nestedWhenWithArgs, invalidWhenWithChildren, whenNestedChildrenInvalid,
        // when/conditions/allOfEmpty
        assert_eq!(
            rules(&when(
                "allOf(thing: 'x') { branch 'a' }\nbranch(pattern: 'x') { not { branch 'b' } }\nanyOf { }\nnot { branch 'a'; branch 'b' }\nnot { }"
            )),
            vec![
                ("JenkinsWhenNesting", 6),
                ("JenkinsWhenNesting", 7),
                ("JenkinsWhenNesting", 8),
                ("JenkinsWhenNesting", 9),
                ("JenkinsWhenNesting", 10),
            ]
        );
        assert_eq!(
            rules(&when(
                "allOf { branch 'a'; anyOf { tag 'v*'; expression { return x } } }\nnot { changeRequest() }\nbeforeAgent true"
            )),
            vec![]
        );
    }

    #[test]
    fn matrix_axes() {
        let matrix = |m: &str| {
            in_stages(&format!(
                "stage('a') {{\n matrix {{\n{m}\n  stages {{ stage('b') {{ steps {{ echo 1 }} }} }}\n }}\n}}"
            ))
        };
        assert_eq!(rules(&matrix("")), vec![("JenkinsMatrixAxes", 5)]);
        assert_eq!(rules(&matrix("axes { }")), vec![("JenkinsMatrixAxes", 6)]);
        let src = matrix(
            "axes {\n axis { name 'OS'; values 'linux', 'mac', 'linux' }\n axis { name 'OS'; values 1, '1' }\n axis { name '1X'; values \"${v}\" }\n axis { values 'a' }\n axis { name 'Y' }\n}\nexcludes { }",
        );
        assert_eq!(
            rules(&src),
            vec![
                ("JenkinsMatrixAxes", 7),
                ("JenkinsMatrixAxes", 8),
                ("JenkinsMatrixAxes", 9),
                ("JenkinsMatrixAxes", 9),
                ("JenkinsMatrixAxes", 10),
                ("JenkinsMatrixAxes", 11),
                ("JenkinsMatrixAxes", 13),
            ]
        );
        let src = matrix(
            "axes { axis { name 'OS'; values 'linux', 'mac' }; axis { name 'B'; values 'x' } }\nexcludes {\n exclude { axis { name 'OS'; values 'linux'; notValues 'mac' } }\n exclude { }\n exclude { axis { name 'OS'; values 'mac' }; axis { name 'B'; notValues 'x' } }\n}",
        );
        assert_eq!(
            rules(&src),
            vec![("JenkinsMatrixAxes", 8), ("JenkinsMatrixAxes", 9)]
        );
    }

    #[test]
    fn input_section() {
        let input = |i: &str| {
            in_stages(&format!(
                "stage('a') {{\n input {{\n{i}\n }}\n steps {{ echo 1 }}\n}}"
            ))
        };
        assert_eq!(
            rules(&input("ok 'Go'\nbanana 'x'\nok 'Again'")),
            vec![
                ("JenkinsInputSection", 5),
                ("JenkinsInputSection", 7),
                ("JenkinsInputSection", 8),
            ]
        );
        assert_eq!(
            rules(&input(
                "message 'Deploy?'\nid 'x'\nok 'Yes'\nsubmitter 'admin'\nsubmitterParameter 'WHO'\nparameters { string(name: 'P') }"
            )),
            vec![]
        );
    }

    #[test]
    fn environment_entries() {
        let env = |e: &str| {
            format!(
                "pipeline {{\n agent any\n environment {{\n{e}\n }}\n stages {{ stage('a') {{ steps {{ echo 1 }} }} }}\n}}\n"
            )
        };
        // errors/duplicateEnvironment, envIdentifierHyphens, additionalInvalidExpressionsInEnvironment
        let src = env(
            "A = env.B\nC = params.D\nE = x ? 'a' : 'b'\nF = 1 + credentials('x')\nG = 'a' - 'b'\nA = 'again'\nenv.H = 'x'\necho 'hi'\nI += 'x'",
        );
        assert_eq!(
            rules(&src),
            (4..=12)
                .map(|l| ("JenkinsEnvironmentEntry", l))
                .collect::<Vec<_>>()
        );
        // environment/nonLiteralEnvironment, readFileInEnv and multilineEnvironment
        let src = env(
            "A = 'b'\nB = \"${env.X}\"\nC = credentials('c')\nD = currentBuild.getNumber()\nE = readFile 'Version'\nF = 'a' + \"b\" + 1\nG = 1\nH = true\nI = '''x\ny'''\n_J = ('k')\nK = -1",
        );
        assert_eq!(rules(&src), vec![]);
        // a comment in the parentheses is no value
        let src = env(
            "A = (/* c */ 'a')\nB = ('a' /* c */)\nC = (/* c */ ('a')) + (// c\n'b')\nD = (/* c */ env.X)",
        );
        assert_eq!(rules(&src), vec![("JenkinsEnvironmentEntry", 8)]);
        // #222: a declaration of one variable with a value is an entry (horizon-sdv's
        // `def kubernetesBasicPodTemplate = \"\"\"...`); its key and value are checked the same.
        // `def H = 1, I = 2` is two such declarations (#287).
        let src = env(
            "def A = \"x\"\nString B = 'y'\nfinal C = credentials('c')\ndef D\ndef E = env.X\ndef (F, G) = ['f', 'g']\ndef H = 1, I = 2\ndef A = 'again'",
        );
        assert_eq!(
            rules(&src),
            [7, 8, 9, 11]
                .map(|l| ("JenkinsEnvironmentEntry", l))
                .to_vec()
        );
    }

    #[test]
    fn environment_declarations_of_several() {
        // each name of `String A = 'x', B = 'y'` is an entry (#426)
        let src = "pipeline {\n agent any\n environment {\n  String A = 'x', B = 'y'\n  String C = 'x', D = env.X\n  A = 'z'\n  B = 'z'\n }\n stages { stage('a') { steps { echo 1 } } }\n}\n";
        let found = [5, 6, 7].map(|l| ("JenkinsEnvironmentEntry", l));
        assert_eq!(rules(src), found.to_vec());
    }

    #[test]
    fn duplicate_options_and_triggers() {
        let src = "pipeline {\n agent any\n options {\n  timeout(time: 1, unit: 'HOURS')\n  skipDefaultCheckout()\n  timeout(time: 2, unit: 'HOURS')\n }\n triggers {\n  cron('H * * * *')\n  cron('H 2 * * *')\n  pollSCM('H * * * *')\n }\n stages { stage('a') { steps { echo 1 } } }\n}\n";
        assert_eq!(
            rules(src),
            vec![
                ("JenkinsDuplicateOption", 6),
                ("JenkinsDuplicateOption", 10)
            ]
        );
    }

    #[test]
    fn tool_versions() {
        let src = "pipeline {\n agent any\n tools {\n  maven\n  jdk 'a', 'b'\n  gradle 'g8'\n }\n stages { stage('a') { steps { echo 1 } } }\n}\n";
        assert_eq!(
            rules(src),
            vec![("JenkinsToolVersion", 4), ("JenkinsToolVersion", 5)]
        );
    }

    #[test]
    fn deep_nesting_is_checked_to_a_limit_without_overflowing() {
        // a mistake n blocks down: found at 3, not checked at 300, and no stack overflow
        let nest = |open: &str, inner: &str, close: &str, n| {
            format!("{}{inner}{}", open.repeat(n), close.repeat(n))
        };
        let stage = |body: &str| {
            format!("pipeline {{\n agent any\n stages {{\n  stage('a') {{ {body} }}\n }}\n}}\n")
        };
        for (n, found) in [(3, true), (300, false)] {
            for (src, rule) in [
                (
                    in_steps(&nest("dir('x') { ", "def y = 1", " }", n)),
                    "JenkinsScriptRequired",
                ),
                (
                    stage(&nest("stages { stage('s') { ", "x = 1", " } }", n)),
                    "JenkinsStatementOutsideSection",
                ),
                (
                    stage(&format!(
                        "when {{ {} }}\n   steps {{ echo 'a' }}",
                        nest("allOf { ", "onBranch 'x'", " }", n)
                    )),
                    "JenkinsUnknownWhenCondition",
                ),
            ] {
                let v = rules(&src);
                assert_eq!(v.iter().any(|r| r.0 == rule), found, "{rule} {n}: {v:?}");
            }
        }
    }
}
