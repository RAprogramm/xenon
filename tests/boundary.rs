// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

use std::{fs, path::Path};

fn visit(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            visit(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn library_code_does_not_print_directly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    visit(&root, &mut files);
    let mut hits = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(env!("CARGO_MANIFEST_DIR"))
            .unwrap_or(&file);
        if rel.starts_with("src/cli")
            || rel == Path::new("src/main.rs")
            || rel.starts_with("src/testing")
        {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let code = content.split("#[cfg(test)]").next().unwrap_or(&content);
        for (line_no, line) in code.lines().enumerate() {
            if line.contains("println!") || line.contains("eprintln!") || line.contains("print!") {
                hits.push(format!(
                    "{file}:{line}: {text}",
                    file = rel.display(),
                    line = line_no + 1,
                    text = line.trim()
                ));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "library code must not print directly; move output to src/cli:\n{hits}",
        hits = hits.join("\n")
    );
}
