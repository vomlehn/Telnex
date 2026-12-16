"""Counts the non-test source statements of the tcs projects checked out
beside tcspecial, in ../tcs*: `make ntss` in tcspecial.

A *source statement* here is a line that carries code: not blank, and not
only a comment, a Python docstring, or the rest of a comment that began on
an earlier line. It is the usual stand-in for a count of statements, and
the same rule for every language, so that the projects can be compared.
A statement written over several lines counts once for each line.

*Non-test* leaves out:

- anything under a directory named tests, test, testing, benches or fuzz;
- files named as tests: test_*.py, *_test.*, *_tests.*, test-*, conftest.py;
- in Rust, every item marked #[cfg(test)] or #[cfg(all(test, ...))], such
  as a file's `mod tests`, and the file such a `mod tests;` is kept in,
  with every module below it;
- generated code, whose first lines say @generated, since nobody writes it.

Another project's software is left out too, written for it or generated
by its tools: anything under a project's top-level directory named for
one, such as tcspecial's cfs and fprime, which hold the cFS and F'
software tcspecial is tested beside. It is used only to verify TCS
software and is not TCS software itself. See OTHER_PROJECTS.

A file with no extension is a shell or Python script as its first line,
its #! line, says.

Only files git tracks, or would track once added, are read: what
.gitignore leaves out, such as build output, is never counted. Symbolic
links are not followed, so a file one project links from another
is counted once, where it lives.

A project is a ../tcs* git checkout whose name is letters, digits and
hyphens (so a renamed ../tcslog-sample.DELETEME is not one), tcspecial
included. Its subprojects are its Rust crates, Python packages and CMake
projects, each the deepest directory below the project's top with a
Cargo.toml holding [package], a pyproject.toml, a setup.py or a
CMakeLists.txt; a file in none of them goes under the first directory of
its path, or "(top)" for one at the top.

Each file is in the category of TCS code its project's categories.toml
puts it in -- operational code, software tools, verification tools,
infrastructure, analysis tools or examples, as "Code categories" in
tcs-helpers' README defines them -- read by tcs-helpers'
operational-names, the one reader of that file. A project with no
categories.toml yet has its operational code told by the names of its
subprojects, a crate's, a Python project's or a CMake project's, by the
same tool's rule, and the rest of it counted as not yet in a category.
The counts are printed a category at a time, each by project and
subproject with its totals, and then the totals of all.

After the counts of code it gives the count of non-test documents,
on a line of its own: each document counted once, whatever forms it is
kept in, by the rules given at DOCUMENT_FORMS.

Run as `python3 tools/ntss.py`, which is what `make ntss` does. With
--csv, it prints instead comma-separated values for a spreadsheet, `make
ntss CSV=1`: a table of one row per subproject, with a header row; after
a blank line, a table of the documents, a row a project and their total;
and after another, the summary, the statements and the documents of all
of them. --tcs-helpers names the
tcs-helpers checkout, ../tcs-helpers by default, and each --skip a
checkout not to count, such as an old copy of a project: `make ntss`
skips those NTSS_SKIP names.
"""

import argparse
import csv
import importlib.machinery
import importlib.util
import re
import subprocess
import sys
import tokenize
import tomllib
from io import StringIO
from pathlib import Path

# Where this repository is -- tools/ is one below its top -- and the
# directory the projects are checked out in.
HERE = Path(__file__).resolve().parent.parent
TOP = HERE.parent

# The columns, in order, and which files are in each.
LANGUAGES = ["Rust", "C/C++", "Python", "Shell", "Make", "Slint"]
EXTENSIONS = {
    ".rs": "Rust",
    ".c": "C/C++",
    ".h": "C/C++",
    ".cc": "C/C++",
    ".cpp": "C/C++",
    ".hpp": "C/C++",
    ".py": "Python",
    ".sh": "Shell",
    ".mk": "Make",
    ".slint": "Slint",
}

# Directories whose contents are tests, wherever they are in a path.
TEST_DIRECTORIES = {"tests", "test", "testing", "benches", "fuzz"}

# Top-level directories of a project that hold code written for another
# project, in its framework and built with its tools: cFS and F'.
OTHER_PROJECTS = {"cfs", "fprime"}

# File names that say a file is a test.
TEST_FILE = re.compile(r"^(test_.*\.py|.*_tests?\..*|test-.*|conftest\.py)$")

# What a subproject's directory holds.
MANIFESTS = ["Cargo.toml", "pyproject.toml", "setup.py", "CMakeLists.txt"]

# A CMake project's name, in its project() command.
CMAKE_PROJECT = re.compile(r"^\s*project\s*\(\s*([A-Za-z0-9_.+-]+)",
                           re.IGNORECASE | re.MULTILINE)

# Where code of a project with no categories.toml, other than its
# operational code, is counted, and the heading it is printed under.
UNCATEGORIZED = "uncategorized"

# The forms a document is kept in, by extension: a page for a browser, or
# the source it is made from, which a reader on GitHub or crates.io reads
# as it is. One document kept in several -- docs/manual.rst and the
# docs/manual.html made from it, a README.md and the index.html made from
# it -- is one document: see document_key. A man page is a file whose
# extension is its section, 1 to 9.
DOCUMENT_FORMS = {".html", ".htm", ".rst", ".md", ".adoc", ".pdf"}

# Plain text, which is a document only in a directory of documents: a .txt
# elsewhere is a fixture, a list of requirements or a build file.
DOCUMENT_DIRECTORIES = {"doc", "docs", "man"}

# Files in a document's form that are not documentation written for a
# reader of the project: licenses and notices, which are law; change logs
# kept by tools; and instructions to an AI assistant.
NOT_DOCUMENTS = re.compile(
    r"^(LICEN[CS]E|COPYING|NOTICE|THIRD-PARTY-NOTICES|CHANGELOG|CLAUDE)"
    r"([-.].*)?$", re.IGNORECASE)
UNCATEGORIZED_HEADING = "Not yet in a category"

# A character literal, which a ' that does not begin one, a Rust lifetime
# or label such as 'a, is told from.
CHAR = re.compile(r"'(\\(u\{[0-9a-fA-F]+\}|x..|.)|[^\\'\n])'")

# The attributes that make a Rust item test-only.
CFG_TEST = re.compile(r"#\s*\[\s*cfg\s*\(\s*(test\s*\)|all\s*\(\s*test\b)")

#: A module kept in a file of its own, `mod tests;`, and whether a test-only
#: attribute comes before it, with any other attributes between.
MOD_FILE = re.compile(
    r"((?:#\s*\[[^\]]*\]\s*)*)(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(\w+)\s*;")


def test_module_files(project, files):
    """Finds the Rust files that hold only test code because a test-only
    `mod name;` names them, and the files of every module below those.

    Args:
        project: The project's directory.
        files:   Each file's path within the project, as listed() gives.

    Returns:
        The set of such files' paths within the project.
    """
    present = set(files)

    def children(relative, test_only):
        """Lists the files of the modules one Rust file declares.

        Args:
            relative:  The file's path within the project.
            test_only: Whether to list only those marked test-only.

        Returns:
            The paths, within the project, of those that exist.
        """
        try:
            code = c_like((project / relative).read_text(
                encoding="utf-8", errors="replace"), rust=True)
        except OSError:
            return []
        # A module's files are beside a lib.rs, main.rs or mod.rs, and in a
        # directory named for the file anywhere else.
        if relative.name in ("lib.rs", "main.rs", "mod.rs"):
            base = relative.parent
        else:
            base = relative.parent / relative.stem
        found = []
        for m in MOD_FILE.finditer(code):
            if test_only and not CFG_TEST.search(m.group(1)):
                continue
            for candidate in (base / f"{m.group(2)}.rs",
                              base / m.group(2) / "mod.rs"):
                if candidate in present:
                    found.append(candidate)
        return found

    tests = set()
    for relative in files:
        if relative.suffix == ".rs":
            tests.update(children(relative, test_only=True))
    waiting = list(tests)
    while waiting:
        for child in children(waiting.pop(), test_only=False):
            if child not in tests:
                tests.add(child)
                waiting.append(child)
    return tests


def language(path):
    """Says which column a file is counted in.

    Args:
        path: The file.

    Returns:
        One of LANGUAGES, or None for a file that is not source.
    """
    if path.name == "Makefile" or path.name == "GNUmakefile":
        return "Make"
    found = EXTENSIONS.get(path.suffix)
    if found is not None:
        return found
    if path.suffix == "":
        try:
            with path.open("rb") as f:
                first = f.readline(128)
        except OSError:
            return None
        if re.match(rb"#!\s*\S*(/|env\s+)(ba|da)?sh\b", first):
            return "Shell"
        if re.match(rb"#!\s*\S*(/|env\s+)python[0-9.]*\b", first):
            return "Python"
    return None


def is_other_project(relative):
    """Says whether a file is code written for another project.

    Args:
        relative: The file's path within its project.

    Returns:
        Whether its first directory is one of OTHER_PROJECTS.
    """
    return len(relative.parts) > 1 and relative.parts[0] in OTHER_PROJECTS


def is_test(relative):
    """Says whether a file is a test by where it is and what it is called.

    Args:
        relative: The file's path within its project.

    Returns:
        Whether it is a test.
    """
    if TEST_DIRECTORIES & set(relative.parts[:-1]):
        return True
    return TEST_FILE.match(relative.name) is not None


def is_generated(text):
    """Says whether a file is generated, as its first lines say.

    Args:
        text: What the file says.

    Returns:
        Whether its first five lines say @generated.
    """
    return "@generated" in "\n".join(text.split("\n", 5)[:5])


def c_like(text, rust):
    """Blanks the comments of a C, C++, Rust or Slint file.

    String and character literals are kept as code, with their contents
    replaced, so that a quote or a brace inside one is not taken for the
    start of a comment or the end of a block.

    Args:
        text: What the file says.
        rust: Whether it is Rust, whose block comments nest, which has
              raw strings, and whose ' may begin a lifetime.

    Returns:
        The text with every comment character a space and every
        literal's contents an S, its newlines where they were.
    """
    out = []
    i = 0
    n = len(text)

    def blank(s):
        return "".join(c if c == "\n" else " " for c in s)

    def literal(s):
        return "".join(c if c == "\n" else "S" for c in s)

    while i < n:
        c = text[i]
        if text.startswith("//", i):
            end = text.find("\n", i)
            end = n if end < 0 else end
            out.append(blank(text[i:end]))
            i = end
        elif text.startswith("/*", i):
            depth = 0
            j = i
            while j < n:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                    if depth == 0 or not rust:
                        break
                else:
                    j += 1
            out.append(blank(text[i:j]))
            i = j
        elif rust and re.match(r'b?r#*"', text[i:i + 260]) and not (
            i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_")
        ):
            m = re.match(r'b?r(#*)"', text[i:])
            close = '"' + m.group(1)
            end = text.find(close, i + m.end())
            end = n if end < 0 else end
            out.append(text[i:i + m.end()])
            out.append(literal(text[i + m.end():end]))
            out.append(text[end:end + len(close)])
            i = end + len(close)
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            out.append('"' + literal(text[i + 1:j]) + '"')
            i = j + 1
        elif c == "'":
            m = CHAR.match(text, i)
            if m is not None:
                inside = literal(m.group(0)[1:-1])
                out.append("'" + inside + "'")
                i = m.end()
            else:
                # A Rust lifetime or label, such as 'a: code.
                out.append(c)
                i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out)


def without_test_items(code):
    """Blanks every Rust item marked test-only.

    Args:
        code: A Rust file with its comments blanked and its literals'
              contents replaced, by c_like.

    Returns:
        The code with each #[cfg(test)] item, its attribute
        included, made spaces.
    """
    chars = list(code)
    for m in CFG_TEST.finditer(code):
        start = m.start()
        i = code.find("]", m.end())
        if i < 0:
            continue
        i += 1
        depth = 0
        end = len(code)
        while i < len(code):
            c = code[i]
            if c in "([":
                depth += 1
            elif c in ")]":
                depth -= 1
            elif c == ";" and depth == 0:
                end = i + 1
                break
            elif c == "{" and depth == 0:
                braces = 0
                while i < len(code):
                    if code[i] == "{":
                        braces += 1
                    elif code[i] == "}":
                        braces -= 1
                        if braces == 0:
                            break
                    i += 1
                end = i + 1
                break
            i += 1
        for k in range(start, min(end, len(chars))):
            if chars[k] != "\n":
                chars[k] = " "
    return "".join(chars)


def python_lines(text):
    """Counts the lines of a Python file that carry code.

    Args:
        text: What the file says.

    Returns:
        How many lines hold a token of a statement that is not only
        a string, which is a docstring.
    """
    lines = set()
    statement = []
    skipped = {
        tokenize.COMMENT,
        tokenize.NL,
        tokenize.INDENT,
        tokenize.DEDENT,
        tokenize.ENCODING,
        tokenize.ENDMARKER,
    }
    try:
        for token in tokenize.generate_tokens(StringIO(text).readline):
            if token.type == tokenize.NEWLINE:
                if not all(t.type == tokenize.STRING
                       for t in statement):
                    spanned(statement, lines)
                statement = []
            elif token.type not in skipped:
                statement.append(token)
    except (tokenize.TokenError, SyntaxError):
        # Not Python this tokenizer can read: counted by lines instead.
        return hash_comment_lines(text)
    spanned(statement, lines)
    return len(lines)


def spanned(tokens, lines):
    """Adds the lines some tokens are on to a set of them.

    Args:
        tokens: The tokens.
        lines: The set of line numbers to add to.
    """
    for t in tokens:
        lines.update(range(t.start[0], t.end[0] + 1))


def hash_comment_lines(text):
    """Counts the lines of a shell script or makefile that carry code.

    Args:
        text: What the file says.

    Returns:
        How many lines are neither blank nor a # comment.
    """
    return sum(1 for line in text.splitlines()
           if line.strip() and not line.lstrip().startswith("#"))


def statements(path, kind):
    """Counts a file's non-test source statements.

    Args:
        path: The file.
        kind: Its language, one of LANGUAGES.

    Returns:
        How many, or 0 for a generated file.
    """
    text = path.read_text(encoding="utf-8", errors="replace")
    if is_generated(text):
        return 0
    if kind == "Python":
        return python_lines(text)
    if kind in ("Shell", "Make"):
        return hash_comment_lines(text)
    code = c_like(text, kind == "Rust")
    if kind == "Rust":
        code = without_test_items(code)
    return sum(1 for line in code.splitlines() if line.strip())


def projects(skip):
    """Finds the projects.

    Args:
        skip: The names of checkouts not to count.

    Returns:
        Each ../tcs* project's main checkout, by name, but those
        skipped. Only the main line of a project is counted: a git
        worktree beside it, whose .git is a file naming the main
        checkout's repository rather than a directory, holds a branch
        being worked on, and counting it would count the project again.
    """
    return sorted(p for p in TOP.glob("tcs*")
                  if re.fullmatch(r"tcs[a-z0-9-]*", p.name)
                  and p.name not in skip
                  and (p / ".git").is_dir())


def subprojects(project, files):
    """Finds a project's subprojects.

    Args:
        project: The project's directory.
        files:   The paths git tracks, relative to it.

    Returns:
        The directories, relative to the project, that are
        subprojects, deepest first.
    """
    found = set()
    for f in files:
        if f.name not in MANIFESTS or f.parent == Path("."):
            continue
        if f.name == "Cargo.toml":
            text = (project / f).read_text(errors="replace")
            if not re.search(r"^\[package\]", text, re.MULTILINE):
                continue
        found.add(f.parent)
    return sorted(found, key=lambda d: -len(d.parts))


def name_of(project, directory):
    """Gives a subproject's name, as its manifest states it.

    Args:
        project:   The project's directory.
        directory: The subproject's, relative to the project.

    Returns:
        The name of the crate, Python project or CMake project the
        directory holds, or the directory's own name where its manifest
        gives none.
    """
    where = project / directory
    try:
        cargo = where / "Cargo.toml"
        if cargo.is_file():
            name = tomllib.loads(cargo.read_text()).get(
                "package", {}).get("name")
            if isinstance(name, str):
                return name
        pyproject = where / "pyproject.toml"
        if pyproject.is_file():
            name = tomllib.loads(pyproject.read_text()).get(
                "project", {}).get("name")
            if isinstance(name, str):
                return name
    except (OSError, tomllib.TOMLDecodeError):
        pass
    setup = where / "setup.py"
    if setup.is_file():
        m = re.search(r"\bname\s*=\s*[\"']([^\"']+)[\"']",
                      setup.read_text(errors="replace"))
        if m is not None:
            return m.group(1)
    cmake = where / "CMakeLists.txt"
    if cmake.is_file():
        m = CMAKE_PROJECT.search(cmake.read_text(errors="replace"))
        if m is not None:
            return m.group(1)
    return directory.name


def subproject_of(relative, dirs):
    """Says which subproject a file is counted under.

    Args:
        relative: The file's path within its project.
        dirs:     The project's subprojects, deepest first.

    Returns:
        The subproject's directory, or None for a file in none.
    """
    for d in dirs:
        if d in relative.parents:
            return d
    return None


def group_of(relative):
    """Names the group a file in no subproject is counted under.

    Args:
        relative: The file's path within its project.

    Returns:
        Its first directory, or "(top)" for a file at the top.
    """
    if len(relative.parts) == 1:
        return "(top)"
    return relative.parts[0]


def listed(project):
    """Lists a project's files as they stand, tracked or new, so that a
    main line in flux is counted as it is: --others adds the files not
    yet added, and --exclude-standard leaves out those git ignores, such
    as build output.

    Args:
        project: The project's directory.

    Returns:
        Each file's path within the project.
    """
    names = subprocess.run(
        ["git", "-C", str(project), "ls-files", "-z", "--cached",
         "--others", "--exclude-standard"],
        capture_output=True, check=True,
    ).stdout.decode("utf-8", errors="replace").split("\0")
    return [Path(f) for f in names if f]


def count(project, rules):
    """Counts a project.

    Args:
        project: The project's directory.
        rules:   tcs-helpers' operational-names, loaded as a module.

    Returns:
        {(category, subproject): {language: statements}}.
    """
    files = listed(project)
    dirs = subprojects(project, files)
    listing = project / "categories.toml"
    table = rules.read_categories(listing) if listing.is_file() else None
    tests = test_module_files(project, files)
    counts = {}
    for relative in files:
        path = project / relative
        if path.is_symlink() or not path.is_file() or is_test(relative):
            continue
        if relative in tests:
            continue
        if is_other_project(relative):
            continue
        kind = language(path)
        if kind is None:
            continue
        n = statements(path, kind)
        if n == 0:
            continue
        directory = subproject_of(relative, dirs)
        group = group_of(relative) if directory is None else str(directory)
        if table is not None:
            category = (rules.category_of(relative, table)
                        or UNCATEGORIZED)
        elif (directory is not None
              and rules.is_operational(name_of(project, directory))):
            category = "operational"
        else:
            category = UNCATEGORIZED
        row = counts.setdefault((category, group), {})
        row[kind] = row.get(kind, 0) + n
    return counts


def document_key(relative):
    """Says which document a file is a form of, or that it is none.

    Args:
        relative: The file's path within its project.

    Returns:
        (directory, name) naming the document, the same for each form of
        it: a README in a directory is its index.html. None where the file
        is not a document.
    """
    if NOT_DOCUMENTS.match(relative.name):
        return None
    suffix = relative.suffix.lower()
    if suffix in DOCUMENT_FORMS:
        pass
    elif suffix == ".txt":
        if not DOCUMENT_DIRECTORIES & set(relative.parts[:-1]):
            return None
    elif not re.fullmatch(r"\.[1-9]", suffix):
        return None
    stem = relative.stem
    if stem.lower() in ("readme", "index"):
        stem = "index"
    return (str(relative.parent), stem)


def documents(project):
    """Counts a project's non-test documents.

    The same files as count() reads, by the same rules: tracked or new,
    not ignored, not a link, not a test, not another project's.

    Args:
        project: The project's directory.

    Returns:
        (documents, of which kept as HTML): a document is one however
        many forms it is kept in, and is HTML where one of them is.
    """
    keys = {}
    for relative in listed(project):
        path = project / relative
        if path.is_symlink() or not path.is_file() or is_test(relative):
            continue
        if is_other_project(relative):
            continue
        key = document_key(relative)
        if key is None:
            continue
        html = relative.suffix.lower() in (".html", ".htm")
        keys[key] = keys.get(key, False) or html
    return len(keys), sum(keys.values())


def table(rows, width):
    """Lays out rows of counts.

    Args:
        rows:  (name, {language: statements}) for each row.
        width: How wide the name column is.

    Returns:
        The lines.
    """
    lines = []
    for name, row in rows:
        cells = [row.get(k, 0) for k in LANGUAGES]
        lines.append(f"  {name:<{width}}"
                 + "".join(f"{c or '':>7}" for c in cells)
                 + f"{sum(cells):>8}")
    return lines


def add(total, row):
    """Adds one row of counts to another.

    Args:
        total: {language: statements}, added to.
        row:   {language: statements}.
    """
    for k, v in row.items():
        total[k] = total.get(k, 0) + v


def load_rules(helpers):
    """Loads tcs-helpers' operational-names, which holds the categories
    and the naming rule.

    Args:
        helpers: The tcs-helpers checkout.

    Returns:
        The tool, as a module.

    Raises:
        SystemExit: The checkout has no operational-names.
    """
    path = helpers / "bin" / "operational-names"
    if not path.is_file():
        sys.exit(f"ntss: no {path}: ntss needs a tcs-helpers checkout, "
                 "0.10.0 or later, for the categories of TCS code")
    loader = importlib.machinery.SourceFileLoader("operational_names",
                                                  str(path))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    module = importlib.util.module_from_spec(spec)
    # Not left beside the tool, in the checkout.
    sys.dont_write_bytecode = True
    loader.exec_module(module)
    return module


def headings(rules):
    """Gives the categories, in the order they are printed, with their
    headings.

    Args:
        rules: tcs-helpers' operational-names, loaded as a module.

    Returns:
        (category, heading) for each, the one for code not yet in a
        category last.
    """
    return (list(rules.CATEGORIES.items())
            + [(UNCATEGORIZED, UNCATEGORIZED_HEADING)])


def print_csv(results, rules, docs):
    """Prints the counts as comma-separated values: a table of the
    statements, a row a subproject; after a blank line, a table of the
    documents, a row a project and their total; and after another, the
    summary of all of it.

    Args:
        results: (project, its counts from count()) for each project.
        rules:   tcs-helpers' operational-names, loaded as a module.
        docs:    (project, (documents, of which HTML)) for each project.
    """
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow(["category", "project", "subproject"] + LANGUAGES
                 + ["Total"])
    for kind, _ in headings(rules):
        for name, counts in results:
            for (c, sub), row in sorted(counts.items()):
                if c != kind:
                    continue
                cells = [row.get(k, 0) for k in LANGUAGES]
                out.writerow([kind, name, sub] + cells + [sum(cells)])
    out.writerow([])
    out.writerow(["project", "documents", "HTML", "other"])
    for name, (total, html) in docs:
        out.writerow([name, total, html, total - html])
    total, html = documents_total(docs)
    out.writerow(["total", total, html, total - html])
    out.writerow([])
    out.writerow(["summary", "count"])
    out.writerow(["non-test source statements", statements_total(results)])
    out.writerow(["non-test documents", total])


def documents_total(docs):
    """Adds up the documents of every project.

    Args:
        docs: (project, (documents, of which HTML)) for each project.

    Returns:
        (documents, of which HTML), of all of them.
    """
    return (sum(t for _, (t, _) in docs), sum(h for _, (_, h) in docs))


def statements_total(results):
    """Adds up the statements of every project, of every category and
    language.

    Args:
        results: (project, its counts from count()) for each project.

    Returns:
        The statements.
    """
    return sum(n for _, counts in results for row in counts.values()
               for n in row.values())


def print_text(results, rules, docs):
    """Prints the counts as tables, a category at a time, and the totals
    of all, and then the documents on a line of their own.

    Args:
        results: (project, its counts from count()) for each project.
        rules:   tcs-helpers' operational-names, loaded as a module.
        docs:    (project, (documents, of which HTML)) for each project.
    """
    names = [s for _, c in results for _, s in c] + ["total"]
    width = max(len(n) for n in names)
    header = (f"    {'':<{width}}"
              + "".join(f"{k:>7}" for k in LANGUAGES) + f"{'Total':>8}")
    grand = {}
    print("Non-test source statements: lines of code, less tests and "
          "generated code")
    for kind, heading in headings(rules):
        if not any(c == kind for _, counts in results for c, _ in counts):
            continue
        print()
        print(heading)
        part = {}
        for name, counts in results:
            rows = {s: r for (c, s), r in counts.items() if c == kind}
            if not rows:
                continue
            total = {}
            for row in rows.values():
                add(total, row)
            add(part, total)
            print()
            print(f"  {name}")
            print(header)
            for line in table(sorted(rows.items())
                              + [("total", total)], width):
                print("  " + line)
        add(grand, part)
        print()
        print(f"  All {heading[0].lower()}{heading[1:]}"
              if kind != UNCATEGORIZED else "  All of it")
        print(header)
        for line in table([("total", part)], width):
            print("  " + line)
    print()
    print("All code")
    print(header)
    for line in table([("total", grand)], width):
        print("  " + line)
    # Not code, so not a column of the tables, but asked for beside them.
    total, html = documents_total(docs)
    print()
    print(f"Non-test documents: {total} ({html} HTML, {total - html} "
          "other), each once in whatever forms")


def main():
    """Prints the counts, a category at a time, as tables or CSV.

    Returns:
        0.
    """
    parser = argparse.ArgumentParser(
        description="Count the tcs projects' non-test source statements.")
    parser.add_argument("--csv", action="store_true",
                        help="print comma-separated values, a row per "
                             "subproject")
    parser.add_argument("--tcs-helpers", type=Path,
                        default=TOP / "tcs-helpers",
                        help="the tcs-helpers checkout "
                             "(default: ../tcs-helpers)")
    parser.add_argument("--skip", action="append", default=[],
                        metavar="NAME",
                        help="a checkout beside this one not to count; "
                             "may be repeated")
    args = parser.parse_args()
    rules = load_rules(args.tcs_helpers)
    found = projects(set(args.skip))
    results = [(p.name, count(p, rules)) for p in found]
    docs = [(p.name, documents(p)) for p in found]
    if args.csv:
        print_csv(results, rules, docs)
    else:
        print_text(results, rules, docs)
    return 0


if __name__ == "__main__":
    sys.exit(main())
