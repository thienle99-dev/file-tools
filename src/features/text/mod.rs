//! UTF-8 text file operations used by Markdown and other text files.

mod archive;
mod archive_files;
mod files;
mod markdown;

pub mod tools;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "text",
    )
}

pub use archive::{
    compare_archives, extract_archive, extract_archive_entry, inspect_archive,
    list_archive_entries, pack_archive, read_archive_entry, replace_archive_entry,
};
pub use archive_files::*;
pub use files::*;
pub use markdown::*;

use archive_files::validate_extraction_root;

use std::path::Path;

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

pub fn read(path: &Path, max_bytes: u64) -> Result<String, String> {
    let metadata = std::fs::metadata(path).map_err(|e| format!("io_error: {e}"))?;
    if metadata.len() > max_bytes {
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("io_error: {e}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    String::from_utf8(bytes).map_err(|e| format!("invalid_utf8: {e}"))
}

fn regular_file_metadata(path: &Path) -> Result<std::fs::Metadata, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|e| format!("io_error: {e}"))?;
    if !metadata.file_type().is_file() {
        return Err("not_a_regular_file: expected a regular file".into());
    }
    Ok(metadata)
}

pub fn write(coordinator: &WriteCoordinator, path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write;
    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    coordinator
        .write(path, &owner, true, |f| f.write_all(content.as_bytes()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn append(
    coordinator: &WriteCoordinator,
    path: &Path,
    content: &str,
    max_bytes: u64,
) -> Result<(), String> {
    use std::io::Write;

    let owner = OwnerId(format!("text:{}", uuid::Uuid::new_v4()));
    let key = coordinator
        .acquire(path, &owner)
        .map_err(|e| e.to_string())?;
    let current = match if key.exists() {
        read(&key, max_bytes)
    } else {
        Ok(String::new())
    } {
        Ok(content) => content,
        Err(error) => {
            coordinator.release(&key, &owner);
            return Err(error);
        }
    };
    let total = current.len() as u64 + content.len() as u64;
    if total > max_bytes {
        coordinator.release(&key, &owner);
        return Err(format!("file_too_large: vượt trần {max_bytes} byte"));
    }
    let mut combined = current;
    combined.push_str(content);
    coordinator
        .write(&key, &owner, true, |f| f.write_all(combined.as_bytes()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_utf8_and_rejects_invalid_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        std::fs::write(&path, "Xin chào\n").unwrap();
        assert_eq!(read(&path, 100).unwrap(), "Xin chào\n");
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(read(&path, 100).unwrap_err().starts_with("invalid_utf8:"));
    }

    #[test]
    fn writes_and_appends_atomically_with_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("note.md");
        let coordinator = WriteCoordinator::new();
        write(&coordinator, &path, "Hello").unwrap();
        append(&coordinator, &path, "!", 6).unwrap();
        assert_eq!(read(&path, 6).unwrap(), "Hello!");
        assert!(append(&coordinator, &path, "?", 6)
            .unwrap_err()
            .starts_with("file_too_large:"));
    }

    #[test]
    fn concurrent_appends_do_not_overwrite_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        let coordinator = std::sync::Arc::new(WriteCoordinator::new());
        write(&coordinator, &path, "").unwrap();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let coordinator = coordinator.clone();
                let path = path.clone();
                std::thread::spawn(move || append(&coordinator, &path, "x", 100))
            })
            .collect();
        let mut succeeded = 0;
        for handle in handles {
            if handle.join().unwrap().is_ok() {
                succeeded += 1;
            }
        }
        assert!(succeeded > 0);
        assert_eq!(read(&path, 100).unwrap(), "x".repeat(succeeded));
    }

    #[test]
    fn markdown_outline_skips_fenced_code_and_reports_lines() {
        let headings = markdown_headings("# Intro\n\n```md\n## example\n```\n  ### Details ###\n");
        assert_eq!(headings.len(), 2);
        assert_eq!(
            (
                headings[0].level,
                headings[0].title.as_str(),
                headings[0].line
            ),
            (1, "Intro", 1)
        );
        assert_eq!(
            (
                headings[1].level,
                headings[1].title.as_str(),
                headings[1].line
            ),
            (3, "Details", 6)
        );
    }

    #[test]
    fn reads_section_until_next_heading_of_same_or_higher_level() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.md");
        std::fs::write(
            &path,
            "# Guide\nintro\n## Install\none\n### Note\ntwo\n## Usage\nthree\n",
        )
        .unwrap();
        assert_eq!(
            markdown_section(&path, 1000, "Install", None).unwrap(),
            "one\n### Note\ntwo\n"
        );
    }

    #[test]
    fn repeated_section_titles_require_occurrence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.md");
        std::fs::write(&path, "# One\na\n# One\nb\n").unwrap();
        assert!(markdown_section(&path, 1000, "One", None)
            .unwrap_err()
            .starts_with("ambiguous_heading:"));
        assert_eq!(
            markdown_section(&path, 1000, "One", Some(2)).unwrap(),
            "b\n"
        );
    }

    #[test]
    fn checks_relative_inline_links_recursively_and_skips_external_or_code() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(
            dir.path().join("index.md"),
            "[ok](nested/guide.md) [bad](missing.md) [web](https://example.com)\n`[code](ghost.md)`\n```md\n[code](ghost2.md)\n```\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("nested/guide.md"), "# Guide\n").unwrap();
        let broken = check_markdown_links(dir.path(), 1000).unwrap();
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].destination, "missing.md");
        assert_eq!(broken[0].line, 1);
    }

    #[test]
    fn lists_relative_and_external_links_with_source_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("links.md");
        std::fs::write(&path, "[local](guide.md)\n[web](https://example.com)\n").unwrap();
        let links = markdown_links(&path, 1000).unwrap();
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].destination, "guide.md");
        assert_eq!(links[1].destination, "https://example.com");
        assert_eq!((links[0].line, links[1].line), (1, 2));
    }

    #[test]
    fn replaces_only_the_requested_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("guide.md");
        let coordinator = WriteCoordinator::new();
        write(
            &coordinator,
            &path,
            "# Guide\nintro\n## Install\nold\n## Usage\nkeep\n",
        )
        .unwrap();
        replace_markdown_section(&coordinator, &path, 1000, "Install", None, "new").unwrap();
        assert_eq!(
            read(&path, 1000).unwrap(),
            "# Guide\nintro\n## Install\nnew\n## Usage\nkeep\n"
        );
    }

    #[test]
    fn validates_duplicate_h1_and_heading_level_jumps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("headings.md");
        std::fs::write(&path, "# Intro\n### Setup\n# Intro\n").unwrap();
        let issues = validate_markdown_headings(&path, 1000).unwrap();
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0].kind, "heading_level_jump");
        assert_eq!(issues[0].line, 2);
        assert_eq!(issues[1].kind, "duplicate_heading");
        assert_eq!(issues[1].related_line, Some(1));
        assert_eq!(issues[2].kind, "multiple_h1");
    }

    #[test]
    fn generates_nested_toc_with_duplicate_anchor_suffixes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("toc.md");
        std::fs::write(&path, "# Quick Start\n## Install\n## Install\n").unwrap();
        assert_eq!(
            generate_markdown_toc(&path, 1000).unwrap(),
            "- [Quick Start](#quick-start)\n  - [Install](#install)\n  - [Install](#install-1)"
        );
    }

    #[test]
    fn validates_missing_image_alt_and_relative_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("images.md");
        std::fs::write(dir.path().join("ok.png"), b"image").unwrap();
        std::fs::write(
            &path,
            "![ ](ok.png) ![missing](bad.png)\n```md\n![](ignored.png)\n```\n",
        )
        .unwrap();
        let issues = validate_markdown_images(&path, 1000).unwrap();
        assert_eq!(issues.len(), 2);
        assert!(issues[0].missing_alt);
        assert!(!issues[0].missing_target);
        assert!(!issues[1].missing_alt);
        assert!(issues[1].missing_target);
    }

    #[test]
    fn extracts_pipe_tables_and_unescapes_pipes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("table.md");
        std::fs::write(&path, "| Name | Value |\n| --- | :---: |\n| A\\|B | 2 |\n").unwrap();
        let tables = extract_markdown_tables(&path, 1000).unwrap();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].headers, ["Name", "Value"]);
        assert_eq!(tables[0].rows, [vec!["A|B".to_string(), "2".to_string()]]);
    }

    #[test]
    fn resolves_full_and_collapsed_reference_links() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("refs.md");
        std::fs::write(
            &path,
            "[ID]: guide.md\n[link][ id ] [ID][] [bad][missing] `[code][nope]`\n",
        )
        .unwrap();
        let report = get_markdown_references(&path, 1000).unwrap();
        assert_eq!(report.definitions.len(), 1);
        assert_eq!(report.unresolved.len(), 1);
        assert_eq!(report.unresolved[0].identifier, "missing");
    }

    #[test]
    fn searches_recursively_with_case_mode_and_result_limit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("a.md"), "Rust\nrust\nother\n").unwrap();
        std::fs::write(dir.path().join("nested/b.md"), "RUST\n").unwrap();
        let insensitive = search_markdown(dir.path(), 1000, "rust", false, 2).unwrap();
        assert_eq!(insensitive.matches.len(), 2);
        assert!(insensitive.truncated);
        let sensitive = search_markdown(dir.path(), 1000, "Rust", true, 10).unwrap();
        assert_eq!(sensitive.matches.len(), 1);
        assert_eq!(
            sensitive.matches[0].source,
            dir.path().join("a.md").to_string_lossy()
        );
    }

    #[test]
    fn lists_files_with_glob_and_recursion() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("one.rs"), "a").unwrap();
        std::fs::write(dir.path().join("two.md"), "b").unwrap();
        std::fs::write(dir.path().join("nested/three.rs"), "ccc").unwrap();
        let result = list_files(dir.path(), true, "*.rs", 10).unwrap();
        assert_eq!(result.files.len(), 2);
        assert!(result.files.iter().any(|file| file.size_bytes == 1));
        assert!(!result.truncated);
    }

    #[test]
    fn reads_requested_line_range_with_pagination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lines.rs");
        std::fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();
        let result = read_file_lines(&path, 100, 2, 2).unwrap();
        assert_eq!(
            result
                .lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>(),
            ["two", "three"]
        );
        assert_eq!(result.next_line, Some(4));
        assert_eq!(result.total_lines, 4);
    }

    #[test]
    fn file_patch_previews_then_applies_unique_expected_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.rs");
        let coordinator = WriteCoordinator::new();
        write(&coordinator, &path, "let value = 1;\n").unwrap();
        let preview = apply_file_patch(&coordinator, &path, 100, "= 1", "= 2", true).unwrap();
        assert!(!preview.applied);
        assert_eq!(read(&path, 100).unwrap(), "let value = 1;\n");
        let applied = apply_file_patch(&coordinator, &path, 100, "= 1", "= 2", false).unwrap();
        assert!(applied.applied);
        assert_eq!(read(&path, 100).unwrap(), "let value = 2;\n");
    }

    #[test]
    fn regex_search_walks_directories_skips_binary_and_caps_matches() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn alpha() {}\nfn beta() {}\n").unwrap();
        std::fs::write(dir.path().join("nested/b.rs"), "fn gamma() {}\n").unwrap();
        std::fs::write(dir.path().join("binary.bin"), [0xff, 0xfe]).unwrap();
        let result = search_files(dir.path(), 1000, r"^fn\s+\w+", true, false, 2).unwrap();
        assert_eq!(result.matches.len(), 2);
        assert!(result.truncated);
        assert_eq!(result.skipped_files, 1);
        assert!(search_files(dir.path(), 1000, "(", true, false, 10)
            .unwrap_err()
            .starts_with("invalid_regex:"));
    }

    #[test]
    fn streamed_search_discards_files_with_invalid_utf8_after_a_match() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid-after-match.bin");
        std::fs::write(&path, b"fn must_not_escape() {}\n\xff").unwrap();

        let matches = search_files(dir.path(), 100, r"^fn ", true, false, 10).unwrap();
        assert_eq!(matches.matches.len(), 0);
        assert_eq!(matches.skipped_files, 1);

        let content = find_files_by_content(dir.path(), 100, r"^fn ", true, false, 10).unwrap();
        assert!(content.files.is_empty());
        assert_eq!(content.skipped_files, 1);
    }

    #[test]
    fn patch_rejects_ambiguous_expected_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("duplicate.rs");
        let coordinator = WriteCoordinator::new();
        write(&coordinator, &path, "x = 1;\nx = 1;\n").unwrap();
        assert!(
            apply_file_patch(&coordinator, &path, 100, "x = 1", "x = 2", false)
                .unwrap_err()
                .starts_with("ambiguous_match:")
        );
        assert_eq!(read(&path, 100).unwrap(), "x = 1;\nx = 1;\n");
    }

    #[test]
    fn byte_reads_and_content_search_handle_binary_and_multiple_files() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let binary = dir.path().join("binary.bin");
        std::fs::write(&binary, [0x00, 0x7f, 0xff, 0x10]).unwrap();
        let first = dir.path().join("first.rs");
        let second = nested.join("second.rs");
        std::fs::write(&first, "fn alpha() {}\nfn beta() {}\n").unwrap();
        std::fs::write(&second, "fn gamma() {}\n").unwrap();

        let bytes = read_file_bytes(&binary, 1, 2).unwrap();
        assert_eq!(bytes.hex, "7fff");
        assert_eq!(bytes.next_offset, Some(3));
        let matches = find_files_by_content(dir.path(), 100, r"^fn ", true, false, 10).unwrap();
        assert_eq!(matches.files.len(), 2);
        assert_eq!(matches.files[0].matching_lines, 2);
        assert_eq!(matches.skipped_files, 1);
    }

    #[test]
    fn batch_reads_and_patches_preflight_all_files_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().join("one.txt");
        let two = dir.path().join("two.txt");
        std::fs::write(&one, "one=1\n").unwrap();
        std::fs::write(&two, "two=2\n").unwrap();
        let paths = vec![one.clone(), two.clone()];
        let read = batch_read_files(&paths, 100).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[1].content, "two=2\n");

        let coordinator = WriteCoordinator::new();
        let invalid = vec![
            TextPatch {
                path: one.clone(),
                expected_text: "one=1".into(),
                replacement_text: "one=9".into(),
            },
            TextPatch {
                path: two.clone(),
                expected_text: "missing".into(),
                replacement_text: "two=9".into(),
            },
        ];
        assert!(batch_apply_patches(&coordinator, &invalid, 100, false).is_err());
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "one=1\n");

        let valid = vec![
            TextPatch {
                path: one.clone(),
                expected_text: "one=1".into(),
                replacement_text: "one=9".into(),
            },
            TextPatch {
                path: two.clone(),
                expected_text: "two=2".into(),
                replacement_text: "two=9".into(),
            },
        ];
        let preview = batch_apply_patches(&coordinator, &valid, 100, true).unwrap();
        assert!(preview.iter().all(|patch| !patch.applied));
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "one=1\n");
        let applied = batch_apply_patches(&coordinator, &valid, 100, false).unwrap();
        assert!(applied.iter().all(|patch| patch.applied));
        assert_eq!(std::fs::read_to_string(&two).unwrap(), "two=9\n");
    }

    #[test]
    fn directory_tree_respects_entry_and_depth_limits() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/one.txt"), "1").unwrap();
        std::fs::write(dir.path().join("a/b/two.txt"), "22").unwrap();
        let tree = get_directory_tree(dir.path(), 1, 10).unwrap();
        assert_eq!(tree.entries.len(), 1);
        assert_eq!(tree.entries[0].kind, "directory");
        let limited = get_directory_tree(dir.path(), 5, 1).unwrap();
        assert_eq!(limited.entries.len(), 1);
        assert!(limited.truncated);

        let ordered = dir.path().join("ordered");
        std::fs::create_dir(&ordered).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(ordered.join(name), name).unwrap();
        }
        let selected = get_directory_tree(&ordered, 1, 2).unwrap();
        assert_eq!(selected.entries.len(), 2);
        assert!(selected.entries[0].path.ends_with("b.txt"));
        assert!(selected.entries[1].path.ends_with("c.txt"));
        assert!(selected.truncated);
    }

    #[test]
    fn zip_archive_preview_create_and_extract_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.txt");
        let archive = dir.path().join("bundle.zip");
        let destination = dir.path().join("extracted");
        std::fs::write(&source, "hello archive\n").unwrap();
        let coordinator = WriteCoordinator::new();
        let preview = archive_files(
            &coordinator,
            "create",
            &archive,
            std::slice::from_ref(&source),
            None,
            1024,
            true,
            false,
        )
        .unwrap();
        assert!(!preview.applied);
        assert!(!archive.exists());
        archive_files(
            &coordinator,
            "create",
            &archive,
            std::slice::from_ref(&source),
            None,
            1024,
            false,
            false,
        )
        .unwrap();
        let extract_preview = archive_files(
            &coordinator,
            "extract",
            &archive,
            &[],
            Some(&destination),
            1024,
            true,
            false,
        )
        .unwrap();
        assert!(!extract_preview.applied);
        assert!(!destination.exists());
        archive_files(
            &coordinator,
            "extract",
            &archive,
            &[],
            Some(&destination),
            1024,
            false,
            false,
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(destination.join("source.txt")).unwrap(),
            "hello archive\n"
        );
    }

    #[test]
    fn zip_extraction_rejects_path_traversal_before_writing() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let archive_path = dir.path().join("unsafe.zip");
        let file = std::fs::File::create(&archive_path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("../escape.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"nope").unwrap();
        archive.finish().unwrap();

        let destination = dir.path().join("output");
        let error = archive_files(
            &WriteCoordinator::new(),
            "extract",
            &archive_path,
            &[],
            Some(&destination),
            1024,
            false,
            false,
        )
        .unwrap_err();
        assert!(error.starts_with("unsafe_archive_path:"), "{error}");
        assert!(!dir.path().join("escape.txt").exists());
    }
}
