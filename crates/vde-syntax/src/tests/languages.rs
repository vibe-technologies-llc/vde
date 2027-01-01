use super::painted;
use crate::{
    Kind,
    Kind::{
        Added, Attribute as Attr, Comment as Note, Constant as Const, Emphasis, Escape as Esc,
        Function as Func, Heading, Key, Keyword as Word, Link, Number as Num, Removed,
        String as Str, Type,
    },
    Language,
};

#[track_caller]
fn shows(language: Language, source: &str, wanted: &[(Kind, &str)]) {
    let found = painted(language, source);
    let found: Vec<(Kind, &str)> = found
        .iter()
        .map(|(kind, text)| (*kind, text.as_str()))
        .collect();

    assert_eq!(found, wanted, "{language:?}:\n{source}");
}

#[test]
fn rust_nests_comments_counts_the_marks_of_raw_strings_and_tells_lifetimes_from_letters() {
    shows(
        Language::Rust,
        "/* one /* two */ still */ let",
        &[(Note, "/* one /* two */ still */"), (Word, "let")],
    );
    shows(
        Language::Rust,
        "r##\"a \"# b\"## x br\"c\\\" 1",
        &[(Str, "r##\"a \"# b\"##"), (Str, "br\"c\\\""), (Num, "1")],
    );
    shows(
        Language::Rust,
        "r#\"over\nthe end\"# 2",
        &[(Str, "r#\"over"), (Str, "the end\"#"), (Num, "2")],
    );
    shows(
        Language::Rust,
        "fn f<'a>(x: &'a str) -> char { 'x' }",
        &[
            (Word, "fn"),
            (Func, "f"),
            (Type, "'a"),
            (Type, "'a"),
            (Type, "str"),
            (Type, "char"),
            (Str, "'x'"),
        ],
    );
    shows(
        Language::Rust,
        "['\\n', '\\'', b'a', '漢']",
        &[(Str, "'\\n'"), (Str, "'\\''"), (Str, "b'a'"), (Str, "'漢'")],
    );
    shows(
        Language::Rust,
        "#[derive(Debug)] println!(\"a\\tb {}\", MAX != Vec::new()); // done",
        &[
            (Attr, "#[derive"),
            (Type, "Debug"),
            (Attr, "println!"),
            (Str, "\"a"),
            (Esc, "\\t"),
            (Str, "b {}\""),
            (Const, "MAX"),
            (Type, "Vec"),
            (Func, "new"),
            (Note, "// done"),
        ],
    );
    shows(
        Language::Rust,
        "\"runs\non\" 1..2 1.5e-3 0xff_u8",
        &[
            (Str, "\"runs"),
            (Str, "on\""),
            (Num, "1"),
            (Num, "2"),
            (Num, "1.5e-3"),
            (Num, "0xff_u8"),
        ],
    );
}

#[test]
fn c_and_its_family_know_their_preprocessor_and_their_strings() {
    shows(
        Language::C,
        "#include <stdio.h>\nint main(void) { return 'a'; } /* x */\n\"no end\nint",
        &[
            (Attr, "#include"),
            (Str, "<stdio.h>"),
            (Type, "int"),
            (Func, "main"),
            (Type, "void"),
            (Word, "return"),
            (Str, "'a'"),
            (Note, "/* x */"),
            (Str, "\"no end"),
            (Type, "int"),
        ],
    );
    shows(
        Language::C,
        "// goes \\\non\nint",
        &[(Note, "// goes \\"), (Note, "on"), (Type, "int")],
    );
    shows(
        Language::Cpp,
        "auto s = R\"x(a )\" b)x\"; int n = 1'000'000; std::vector<Item> v;",
        &[
            (Word, "auto"),
            (Str, "R\"x(a )\" b)x\""),
            (Type, "int"),
            (Num, "1'000'000"),
            (Type, "Item"),
        ],
    );
    shows(
        Language::CSharp,
        "var a = @\"c:\\x \"\"y\"\"\"; $\"n {count}\" [Fact] \"\"\"\nraw \" here\n\"\"\";",
        &[
            (Word, "var"),
            (Str, "@\"c:\\x "),
            (Esc, "\"\""),
            (Str, "y"),
            (Esc, "\"\""),
            (Str, "\""),
            (Str, "$\"n "),
            (Esc, "{"),
            (Esc, "}"),
            (Str, "\""),
            (Type, "Fact"),
            (Str, "\"\"\""),
            (Str, "raw \" here"),
            (Str, "\"\"\""),
        ],
    );
    shows(
        Language::Java,
        "@Override public String f() { return \"\"\"\n  text \"block\"\n  \"\"\"; }",
        &[
            (Attr, "@Override"),
            (Word, "public"),
            (Type, "String"),
            (Func, "f"),
            (Word, "return"),
            (Str, "\"\"\""),
            (Str, "  text \"block\""),
            (Str, "  \"\"\""),
        ],
    );
    shows(
        Language::Kotlin,
        "val s = \"a $b ${c.d} e\" /* /* */ */ fun",
        &[
            (Word, "val"),
            (Str, "\"a "),
            (Const, "$b"),
            (Str, " "),
            (Esc, "${"),
            (Esc, "}"),
            (Str, " e\""),
            (Note, "/* /* */ */"),
            (Word, "fun"),
        ],
    );
    shows(
        Language::Swift,
        "let a = \"n \\(count + 1) m\" #\"raw \\( \"#",
        &[
            (Word, "let"),
            (Str, "\"n "),
            (Esc, "\\("),
            (Num, "1"),
            (Esc, ")"),
            (Str, " m\""),
            (Str, "#\"raw \\( \"#"),
        ],
    );
    shows(
        Language::Go,
        "func f() { s := `raw\n\\n` + 'x' + nil }",
        &[
            (Word, "func"),
            (Func, "f"),
            (Str, "`raw"),
            (Str, "\\n`"),
            (Str, "'x'"),
            (Const, "nil"),
        ],
    );
    shows(
        Language::Zig,
        "const s = @import(\"std\"); // c\n  \\\\ a \"line\"\nvar x: u8 = undefined;",
        &[
            (Word, "const"),
            (Func, "@import"),
            (Str, "\"std\""),
            (Note, "// c"),
            (Str, "\\\\ a \"line\""),
            (Word, "var"),
            (Type, "u8"),
            (Const, "undefined"),
        ],
    );
}

#[test]
fn scripts_of_the_web_tell_regular_expressions_from_division_and_read_templates() {
    shows(
        Language::JavaScript,
        "const a = b / c / 2; const r = /a[/]b\\//g.test(x);",
        &[
            (Word, "const"),
            (Num, "2"),
            (Word, "const"),
            (Str, "/a[/]b\\//g"),
            (Func, "test"),
        ],
    );
    shows(
        Language::JavaScript,
        "return /x/; (a) / 2; arr[0] / 3; <br /> </div>",
        &[
            (Word, "return"),
            (Str, "/x/"),
            (Num, "2"),
            (Num, "0"),
            (Num, "3"),
        ],
    );
    shows(
        Language::JavaScript,
        "`a ${ f({x: 1}) + `in ${y}` } z\nstill` + 'no\nend",
        &[
            (Str, "`a "),
            (Esc, "${"),
            (Func, "f"),
            (Num, "1"),
            (Str, "`in "),
            (Esc, "${"),
            (Esc, "}"),
            (Str, "`"),
            (Esc, "}"),
            (Str, " z"),
            (Str, "still`"),
            (Str, "'no"),
        ],
    );
    shows(
        Language::TypeScript,
        "interface A { b?: string; } @Component class C<T> {}",
        &[
            (Word, "interface"),
            (Type, "A"),
            (Type, "string"),
            (Attr, "@Component"),
            (Word, "class"),
            (Type, "C"),
            (Type, "T"),
        ],
    );
}

#[test]
fn in_data_the_keys_are_told_from_the_values() {
    shows(
        Language::Json,
        "{ \"a\\n\": \"b\", \"c\" : [1.5, true, null] } // note",
        &[
            (Key, "\"a\\n\""),
            (Str, "\"b\""),
            (Key, "\"c\""),
            (Num, "1.5"),
            (Const, "true"),
            (Const, "null"),
            (Note, "// note"),
        ],
    );
    shows(
        Language::Yaml,
        "---\n- name: x y # c\n  \"q: k\": 'it''s: no'\n  n: 42\n  on: {a: true, b: [z, 2]}\n  url: http://x:80/#a\n  run: |\n    echo: not a key\n\n  after: &one !!str *one",
        &[
            (Key, "name"),
            (Note, "# c"),
            (Key, "\"q: k\""),
            (Str, "'it''s: no'"),
            (Key, "n"),
            (Num, "42"),
            (Key, "on"),
            (Key, "a"),
            (Const, "true"),
            (Key, "b"),
            (Num, "2"),
            (Key, "url"),
            (Key, "run"),
            (Str, "    echo: not a key"),
            (Key, "after"),
            (Attr, "&one"),
            (Type, "!!str"),
            (Attr, "*one"),
        ],
    );
    shows(
        Language::Yaml,
        "a: \"runs\n  on: still\" # c\nb: 1",
        &[
            (Key, "a"),
            (Str, "\"runs"),
            (Str, "  on: still\""),
            (Note, "# c"),
            (Key, "b"),
            (Num, "1"),
        ],
    );
    shows(
        Language::Toml,
        "[a.b] # t\nname = \"x # y\"\nlist = [\n  \"a\", 1979-05-27,\n  [2],\n]\nt = { k = false }\nlong = \"\"\"\nkey = not\n\"\"\"\n[[c]]",
        &[
            (Heading, "[a.b]"),
            (Note, "# t"),
            (Key, "name"),
            (Str, "\"x # y\""),
            (Key, "list"),
            (Str, "\"a\""),
            (Num, "1979-05-27"),
            (Num, "2"),
            (Key, "t"),
            (Key, "k"),
            (Const, "false"),
            (Key, "long"),
            (Str, "\"\"\""),
            (Str, "key = not"),
            (Str, "\"\"\""),
            (Heading, "[[c]]"),
        ],
    );
    shows(
        Language::Ini,
        "; c\n[Desktop Entry]\nName=A#1\nExec=vde-editor %F\n# c\nRestartSec = 5\nEnabled=yes",
        &[
            (Note, "; c"),
            (Heading, "[Desktop Entry]"),
            (Key, "Name"),
            (Key, "Exec"),
            (Esc, "%F"),
            (Note, "# c"),
            (Key, "RestartSec"),
            (Num, "5"),
            (Key, "Enabled"),
            (Const, "yes"),
        ],
    );
}

#[test]
fn a_page_of_the_web_colours_its_scripts_and_styles_as_what_they_are() {
    shows(
        Language::Html,
        "<!DOCTYPE html>\n<p class=\"a\" id=b>x &amp; y<!-- c\nd --></p>",
        &[
            (Attr, "<!DOCTYPE html>"),
            (Word, "<p"),
            (Attr, "class"),
            (Str, "\"a\""),
            (Attr, "id"),
            (Str, "b"),
            (Word, ">"),
            (Esc, "&amp;"),
            (Note, "<!-- c"),
            (Note, "d -->"),
            (Word, "</p>"),
        ],
    );
    shows(
        Language::Html,
        "<script type=\"module\">\nconst a = \"</p>\"; /* c */\n</script><style>p { color: #fff }</style>let",
        &[
            (Word, "<script"),
            (Attr, "type"),
            (Str, "\"module\""),
            (Word, ">"),
            (Word, "const"),
            (Str, "\"</p>\""),
            (Note, "/* c */"),
            (Word, "</script><style>p"),
            (Key, "color"),
            (Const, "#fff"),
            (Word, "</style>"),
        ],
    );
    shows(
        Language::Html,
        "<script>/* not closed\n</script><b>",
        &[
            (Word, "<script>"),
            (Note, "/* not closed"),
            (Word, "</script><b>"),
        ],
    );
    shows(
        Language::Xml,
        "<?xml version=\"1.0\"?><svg:g d='1\n2'/><![CDATA[<not>]]>",
        &[
            (Attr, "<?xml version=\"1.0\"?>"),
            (Word, "<svg:g"),
            (Attr, "d"),
            (Str, "'1"),
            (Str, "2'"),
            (Word, "/>"),
            (Str, "<![CDATA[<not>]]>"),
        ],
    );
    shows(
        Language::Php,
        "<h1><?php echo \"a $b\"; // c ?></h1>\n<?php\n$x = <<<EOT\n  hi $you\n  EOT;\nif",
        &[
            (Word, "<h1>"),
            (Attr, "<?php"),
            (Word, "echo"),
            (Str, "\"a "),
            (Const, "$b"),
            (Str, "\""),
            (Note, "// c "),
            (Attr, "?>"),
            (Word, "</h1>"),
            (Attr, "<?php"),
            (Const, "$x"),
            (Str, "<<<EOT"),
            (Str, "  hi "),
            (Const, "$you"),
            (Str, "  EOT"),
            (Word, "if"),
        ],
    );
}

#[test]
fn style_sheets_tell_selectors_properties_and_values_apart() {
    shows(
        Language::Css,
        "@media print { a:hover, .b #c { margin: 0 2px; color: var(--x); } }",
        &[
            (Word, "@media"),
            (Word, "print"),
            (Word, "a"),
            (Attr, ":hover"),
            (Type, ".b"),
            (Const, "#c"),
            (Key, "margin"),
            (Num, "0"),
            (Num, "2px"),
            (Key, "color"),
            (Func, "var"),
            (Const, "--x"),
        ],
    );
    shows(
        Language::Scss,
        "$gap: 4px; // c\n.a {\n  &:focus { width: calc($gap * 2) }\n  background: url(//x/y.png);\n}",
        &[
            (Key, "$gap"),
            (Num, "4px"),
            (Note, "// c"),
            (Type, ".a"),
            (Word, "&"),
            (Attr, ":focus"),
            (Key, "width"),
            (Func, "calc"),
            (Const, "$gap"),
            (Num, "2"),
            (Key, "background"),
            (Func, "url"),
            (Str, "//x/y.png"),
        ],
    );
}

#[test]
fn python_reads_its_prefixes_its_triple_quotes_and_its_decorators() {
    shows(
        Language::Python,
        "@cache\ndef f(a @ b): return rb'\\d' + f\"{a!r}{{}}\" + \"x\\n\"",
        &[
            (Attr, "@cache"),
            (Word, "def"),
            (Func, "f"),
            (Word, "return"),
            (Str, "rb'\\d'"),
            (Str, "f\""),
            (Esc, "{"),
            (Esc, "}{{"),
            (Str, "}}\""),
            (Str, "\"x"),
            (Esc, "\\n"),
            (Str, "\""),
        ],
    );
    shows(
        Language::Python,
        "\"\"\"doc 'x'\n# no comment\n\"\"\" # yes\nr'''\nq''' 'no end\nif self is None:",
        &[
            (Str, "\"\"\"doc 'x'"),
            (Str, "# no comment"),
            (Str, "\"\"\""),
            (Note, "# yes"),
            (Str, "r'''"),
            (Str, "q'''"),
            (Str, "'no end"),
            (Word, "if"),
            (Const, "self"),
            (Word, "is"),
            (Const, "None"),
        ],
    );
}

#[test]
fn shells_read_their_documents_and_what_is_run_within_their_strings() {
    shows(
        Language::Shell,
        "# c\nA=1 echo \"$HOME $(date '+%s') ${x#y}\" 'no $x' a#b $# -n",
        &[
            (Note, "# c"),
            (Key, "A"),
            (Num, "1"),
            (Func, "echo"),
            (Str, "\""),
            (Const, "$HOME"),
            (Str, " "),
            (Esc, "$("),
            (Func, "date"),
            (Str, "'+%s'"),
            (Esc, ")"),
            (Str, " "),
            (Const, "${x#y}"),
            (Str, "\""),
            (Str, "'no $x'"),
            (Const, "$#"),
            (Attr, "-n"),
        ],
    );
    shows(
        Language::Shell,
        "cat <<EOF && cat <<-'B'\n$a \\$b\nEOF\n$c\n\tB\nif true; then x=$((1<<2)); fi",
        &[
            (Func, "cat"),
            (Str, "EOF"),
            (Func, "cat"),
            (Str, "'B'"),
            (Const, "$a"),
            (Str, " "),
            (Esc, "\\$"),
            (Str, "b"),
            (Str, "EOF"),
            (Str, "$c"),
            (Str, "\tB"),
            (Word, "if"),
            (Func, "true"),
            (Word, "then"),
            (Key, "x"),
            (Esc, "$(("),
            (Num, "1"),
            (Num, "2"),
            (Esc, ")"),
            (Word, "fi"),
        ],
    );
    shows(
        Language::Fish,
        "function f; set -x A 'b\\'c' \"$d\"; end",
        &[
            (Word, "function"),
            (Func, "f"),
            (Func, "set"),
            (Attr, "-x"),
            (Str, "'b"),
            (Esc, "\\'"),
            (Str, "c'"),
            (Str, "\""),
            (Const, "$d"),
            (Str, "\""),
            (Word, "end"),
        ],
    );
    shows(
        Language::PowerShell,
        "<# c\n#> $a = Get-Item -Path \"x `n $b\" @\"\ny \" $c\n\"@ | ForEach-Object",
        &[
            (Note, "<# c"),
            (Note, "#>"),
            (Const, "$a"),
            (Func, "Get-Item"),
            (Attr, "-Path"),
            (Str, "\"x "),
            (Esc, "`n"),
            (Str, " "),
            (Const, "$b"),
            (Str, "\""),
            (Str, "@\""),
            (Str, "y \" "),
            (Const, "$c"),
            (Str, "\"@"),
            (Func, "ForEach-Object"),
        ],
    );
}

#[test]
fn markdown_shows_its_headings_emphasis_code_links_and_lists() {
    shows(
        Language::Markdown,
        "# One\nTwo\n===\n- **bold** and *it*, `a*b`, snake_case_name\n1. [x](y) <https://z> \\*\n> said <!-- c -->",
        &[
            (Heading, "# One"),
            (Heading, "==="),
            (Word, "-"),
            (Emphasis, "**bold**"),
            (Emphasis, "*it*"),
            (Str, "`a*b`"),
            (Word, "1."),
            (Link, "[x]"),
            (Str, "(y)"),
            (Link, "<https://z>"),
            (Esc, "\\*"),
            (Note, ">"),
            (Note, "<!-- c -->"),
        ],
    );
    shows(
        Language::Markdown,
        "```rust\n# not a heading\nlet s = \"\n```\nplain\n~~~\n**x**\n~~~",
        &[
            (Attr, "```rust"),
            (Word, "let"),
            (Str, "\""),
            (Attr, "```"),
            (Attr, "~~~"),
            (Str, "**x**"),
            (Attr, "~~~"),
        ],
    );
}

#[test]
fn brackets_and_marks_that_are_never_closed_hide_none_of_what_is_closed_after_them() {
    shows(
        Language::Markdown,
        "[[a [b](c\\)(d)) ![e[f]][g] [h](( _i __j *k_ *l* \\[m (n)",
        &[
            (Link, "[b]"),
            (Str, "(c\\)(d))"),
            (Link, "![e[f]][g]"),
            (Emphasis, "_i __j *k_"),
            (Emphasis, "*l*"),
            (Esc, "\\["),
        ],
    );
    shows(
        Language::Markdown,
        "__a _b **c *d* e_ [x]: y",
        &[(Emphasis, "_b **c *d* e_")],
    );
    shows(
        Language::JavaScript,
        "(/[/a/gi, /b\\/c/, /[\n(/b\\/[/]c/, /[",
        &[(Str, "/a/gi"), (Str, "/b\\/c/"), (Str, "/b\\/[/]c/")],
    );
}

#[test]
fn a_patch_marks_what_it_adds_and_takes_away() {
    shows(
        Language::Diff,
        "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@ fn x\n--- was a comment\n+++ is one\n same\ndiff --git a/y b/y\n-loose",
        &[
            (Word, "diff --git a/x b/x"),
            (Heading, "--- a/x"),
            (Heading, "+++ b/x"),
            (Attr, "@@ -1,2 +1,2 @@"),
            (Removed, "--- was a comment"),
            (Added, "+++ is one"),
            (Word, "diff --git a/y b/y"),
            (Removed, "-loose"),
        ],
    );
}

#[test]
fn recipes_of_builds_and_images_are_read() {
    shows(
        Language::Makefile,
        "CC ?= gcc # c\n$(B)/x: a.c | b\n\t@$(CC) -o $@ \"$<\"\nifeq ($(X),1)\nendif",
        &[
            (Key, "CC"),
            (Note, "# c"),
            (Const, "$(B)"),
            (Func, "/x"),
            (Const, "$(CC)"),
            (Const, "$@"),
            (Str, "\"$<\""),
            (Word, "ifeq"),
            (Const, "$(X)"),
            (Word, "endif"),
        ],
    );
    shows(
        Language::Dockerfile,
        "# c\nFROM alpine:3 AS base\nRUN apk add x && \\\n    echo \"$HOME\"\nENV A=1",
        &[
            (Note, "# c"),
            (Word, "FROM"),
            (Word, "RUN"),
            (Func, "apk"),
            (Esc, "\\"),
            (Func, "echo"),
            (Str, "\""),
            (Const, "$HOME"),
            (Str, "\""),
            (Word, "ENV"),
            (Num, "1"),
        ],
    );
    shows(
        Language::CMake,
        "#[[ a\nb ]]\nif(ON) # c\n  set(X \"${Y} z\")\nendif()",
        &[
            (Note, "#[[ a"),
            (Note, "b ]]"),
            (Word, "if"),
            (Const, "ON"),
            (Note, "# c"),
            (Func, "set"),
            (Str, "\""),
            (Esc, "${"),
            (Esc, "}"),
            (Str, " z\""),
            (Word, "endif"),
        ],
    );
}

#[test]
fn the_other_languages_know_their_comments_and_strings() {
    shows(
        Language::Ruby,
        "=begin\nx\n=end\ndef f(a) = puts(\"#{a} b\", :sym, %w[c d], /e#/, <<~X)\n  in #{it}\n  X\n@v ? a % 2 : b # c",
        &[
            (Note, "=begin"),
            (Note, "x"),
            (Note, "=end"),
            (Word, "def"),
            (Func, "f"),
            (Func, "puts"),
            (Str, "\""),
            (Esc, "#{"),
            (Esc, "}"),
            (Str, " b\""),
            (Const, ":sym"),
            (Str, "%w[c d]"),
            (Str, "/e#/"),
            (Str, "<<~X"),
            (Str, "  in #{it}"),
            (Str, "  X"),
            (Const, "@v"),
            (Num, "2"),
            (Note, "# c"),
        ],
    );
    shows(
        Language::Perl,
        "my @a = split(/#/, $s); $x =~ s{a#}{b}g; print q(#), $#a, <<\"E\";\n# in\nE\n=head1\ndoc\n=cut\nif",
        &[
            (Word, "my"),
            (Const, "@a"),
            (Word, "split"),
            (Str, "/#/"),
            (Const, "$s"),
            (Const, "$x"),
            (Str, "s{a#}{b}"),
            (Word, "print"),
            (Str, "q(#)"),
            (Const, "$#a"),
            (Str, "<<\"E\""),
            (Str, "# in"),
            (Str, "E"),
            (Note, "=head1"),
            (Note, "doc"),
            (Note, "=cut"),
            (Word, "if"),
        ],
    );
    shows(
        Language::Lua,
        "local s = [==[ a ]] b\n]==] --[[ c\nd ]] -- e\nreturn nil",
        &[
            (Word, "local"),
            (Str, "[==[ a ]] b"),
            (Str, "]==]"),
            (Note, "--[[ c"),
            (Note, "d ]]"),
            (Note, "-- e"),
            (Word, "return"),
            (Const, "nil"),
        ],
    );
    shows(
        Language::Sql,
        "SELECT 'it''s', \"Col\" FROM t -- c\nwhere $q$ a ' b $q$ = 1 /* d\n*/",
        &[
            (Word, "SELECT"),
            (Str, "'it"),
            (Esc, "''"),
            (Str, "s'"),
            (Str, "\"Col\""),
            (Word, "FROM"),
            (Note, "-- c"),
            (Word, "where"),
            (Str, "$q$ a ' b $q$"),
            (Num, "1"),
            (Note, "/* d"),
            (Note, "*/"),
        ],
    );
    shows(
        Language::Haskell,
        "{- a {- b -} c -}\nf' :: Int -> Char\nf' x = 'a' --> \"s\" -- d",
        &[
            (Note, "{- a {- b -} c -}"),
            (Func, "f'"),
            (Type, "Int"),
            (Type, "Char"),
            (Str, "'a'"),
            (Str, "\"s\""),
            (Note, "-- d"),
        ],
    );
    shows(
        Language::Nix,
        "let a-b = ''\n  ''${x} ${y} '''\n''; in { p = ./q.nix; n = <nixpkgs>; } # c",
        &[
            (Word, "let"),
            (Key, "a-b"),
            (Str, "''"),
            (Str, "  "),
            (Esc, "''$"),
            (Str, "{x} "),
            (Esc, "${"),
            (Esc, "}"),
            (Str, " "),
            (Esc, "'''"),
            (Str, "''"),
            (Word, "in"),
            (Key, "p"),
            (Str, "./q.nix"),
            (Key, "n"),
            (Str, "<nixpkgs>"),
            (Note, "# c"),
        ],
    );
    shows(
        Language::Wgsl,
        "@vertex fn main() -> vec4f { /* /* */ */ return 1.0; }",
        &[
            (Attr, "@vertex"),
            (Word, "fn"),
            (Func, "main"),
            (Type, "vec4f"),
            (Note, "/* /* */ */"),
            (Word, "return"),
            (Num, "1.0"),
        ],
    );
    shows(
        Language::Slang,
        "#define A 1\n[shader(\"compute\")] void main(uint3 id) {}",
        &[
            (Attr, "#define"),
            (Type, "A"),
            (Num, "1"),
            (Func, "shader"),
            (Str, "\"compute\""),
            (Type, "void"),
            (Func, "main"),
            (Type, "uint3"),
        ],
    );
    shows(
        Language::Assembly,
        "  .globl _start\n_start: mov $1, %rax # c\n  add r0, r1, #2 ; d",
        &[
            (Attr, ".globl"),
            (Func, "_start:"),
            (Word, "mov"),
            (Num, "1"),
            (Const, "%rax"),
            (Note, "# c"),
            (Word, "add"),
            (Const, "r0"),
            (Const, "r1"),
            (Num, "2"),
            (Note, "; d"),
        ],
    );
}
