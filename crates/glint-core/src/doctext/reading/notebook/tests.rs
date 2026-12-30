use super::*;
use std::path::PathBuf;

struct File(PathBuf);

impl File {
    fn new(name: &str, notebook: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-notebook-{name}-{}.ipynb", std::process::id()));
        std::fs::write(&path, notebook).unwrap();
        Self(path)
    }

    fn read(&self) -> String {
        let mut markdown = Markdown::new(1 << 20);
        read(&self.0, &mut markdown).unwrap();
        markdown.finish().text
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn a_notebook_reads_as_its_texts_its_code_and_what_came_of_it() {
    let file = File::new(
        "reads",
        r##"{"nbformat": 4, "metadata": {"language_info": {"name": "julia"}}, "cells": [
            {"cell_type": "markdown", "source": ["# Title\n", "![p](attachment:a.png)\n", "```\n", "never ended"],
             "attachments": {"a.png": {"image/png": "iVBO\nRw0KGgo="}}},
            {"cell_type": "code", "execution_count": 1, "source": "a = '```'", "outputs": [
                {"output_type": "stream", "name": "stdout", "text": ["10%\r", "100%\r\n", "\u001b[31mred\u001b[0m"]},
                {"output_type": "display_data", "data": {"image/png": "iVBORw0KGgo=", "text/plain": "<Figure>"}},
                {"output_type": "execute_result", "data": {"text/html": ["<table><tr><td>a</td><td>b</td></tr></table>"], "text/plain": "a b"}},
                {"output_type": "execute_result", "data": {"application/json": {"x": 1}, "text/plain": "x"}},
                {"output_type": "error", "ename": "E", "evalue": "why", "traceback": []}]},
            {"cell_type": "raw", "source": "as *it* is"}]}"##,
    );
    let place = "part:0/a.png";
    let reads = format!(
        "# Title\n![p]({place})\n```\nnever ended\n```\n\n````julia\na = '```'\n````\n\n```\n100%\nred\n```\n\n\
        <img src=\"part:1/1.png\" alt=\"\">\n\n| a | b |\n| --- | --- |\n\n```\nx\n```\n\n```\nE: why\n```\n\n```\nas *it* is\n```"
    );
    assert_eq!(file.read(), reads);
    let png = b"\x89PNG\r\n\x1a\n";
    assert_eq!(picture(&file.0, "0/a.png").unwrap(), png);
    assert_eq!(picture(&file.0, "1/1.png").unwrap(), png);
    for nowhere in ["1/0.png", "9/0.png", "1/1.svg", "x"] {
        assert!(matches!(picture(&file.0, nowhere), Err(Error::NoPart)), "{nowhere}");
    }
}

#[test]
fn one_of_before_2015_reads_too() {
    let file = File::new(
        "old",
        r#"{"nbformat": 3, "worksheets": [{"cells": [
            {"cell_type": "heading", "level": 2, "source": ["Old"]},
            {"cell_type": "code", "language": "python", "input": ["1 + 1"], "outputs": [
                {"output_type": "pyout", "text": ["2"]}, {"output_type": "display_data", "png": "iVBORw0KGgo="}]}]}]}"#,
    );
    assert_eq!(
        file.read(),
        "## Old\n\n```python\n1 + 1\n```\n\n```\n2\n```\n\n<img src=\"part:1/1.png\" alt=\"\">"
    );
    assert_eq!(picture(&file.0, "1/1.png").unwrap().len(), 8);
}

#[test]
fn what_isnt_a_notebook_says_so() {
    for text in ["", "[1", r#"{"cells": 1}"#] {
        let file = File::new("none", text);
        assert!(
            matches!(read(&file.0, &mut Markdown::new(100)), Err(Error::Json(_))),
            "{text}"
        );
    }
    let file = File::new("none", "{}");
    assert_eq!(file.read(), "");
}

#[test]
fn what_python_writes_and_json_doesnt_have_is_read() {
    let file = File::new(
        "python",
        "\u{feff}{\"cells\": [{\"cell_type\": \"code\", \"source\": \"a \\\"NaN\\\" b\", \"attachments\": null, \"outputs\": [
            {\"output_type\": \"error\", \"ename\": \"E\", \"evalue\": null},
            {\"output_type\": \"display_data\", \"metadata\": {\"x\": NaN, \"y\": [-Infinity, Infinity]}, \"data\": {\"text/plain\": \"Infinity\"}}]}]}",
    );
    assert_eq!(
        file.read(),
        "```python\na \"NaN\" b\n```\n\n```\nE: \n```\n\n```\nInfinity\n```"
    );
}

#[test]
fn an_attachment_is_found_by_its_name_in_an_address() {
    let file = File::new(
        "encoded",
        r#"{"cells": [{"cell_type": "markdown", "source": "![p](attachment:a%20b.png)",
            "attachments": {"a b.png": {"image/png": "iVBORw0KGgo="}}}]}"#,
    );
    assert_eq!(file.read(), "![p](part:0/a%20b.png)");
    assert_eq!(picture(&file.0, "0/a%20b.png").unwrap().len(), 8);
}

#[test]
fn a_big_picture_in_a_text_leaves_the_text_its_room() {
    let picture_in = |size: usize| format!("data:image/png;base64,{}", "iVBORw0KGgoA".repeat(size / 9));
    let source = format!("![a]({}) and ![b]({}) end", picture_in(90), picture_in(300_000));
    let notebook = serde_json::json!({"cells": [
        {"cell_type": "markdown", "source": source},
        {"cell_type": "markdown", "source": "after"}]});
    let file = File::new("written", &notebook.to_string());
    let mut markdown = Markdown::new(4 << 10);
    read(&file.0, &mut markdown).unwrap();
    let small = picture_in(90);
    assert_eq!(
        markdown.finish().text,
        format!("![a]({small}) and ![b](part:0/written-0) end\n\nafter")
    );
    let bytes = picture(&file.0, "0/written-0").unwrap();
    assert!(
        bytes.starts_with(b"\x89PNG") && bytes.len() > 299_000,
        "{}",
        bytes.len()
    );
    assert!(matches!(picture(&file.0, "0/written-1"), Err(Error::NoPart)));
}

#[test]
fn a_language_that_is_none_isnt_written_after_the_fence() {
    let file = File::new(
        "language",
        r#"{"metadata": {"language_info": {"name": "a\n```\n# Out"}}, "cells": [{"cell_type": "code", "source": "1"}]}"#,
    );
    assert!(!file.read().contains("Out"), "{}", file.read());
}
