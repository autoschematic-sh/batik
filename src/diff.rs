use std::time::Duration;

use serde::Serialize;
use similar::{DiffTag, TextDiff};

// Keep ranges instead of copying every line into a row object. A two-megabyte
// file of short lines can otherwise generate tens of megabytes of GUI data.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    row: usize,
    local: usize,
    remote: usize,
    local_len: usize,
    remote_len: usize,
    changed: bool,
}

#[derive(Serialize)]
pub struct Comparison {
    segments: Vec<Segment>,
    rows: usize,
    changes: Vec<usize>,
    added: usize,
    removed: usize,
}

pub fn compare(local: &str, remote: &str) -> Comparison {
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(450))
        .diff_lines(remote, local);
    let mut result = Comparison {
        segments: vec![],
        rows: 0,
        changes: vec![],
        added: 0,
        removed: 0,
    };
    for op in diff.ops() {
        let old = op.old_range();
        let new = op.new_range();
        let changed = op.tag() != DiffTag::Equal;
        if changed {
            result.changes.push(result.rows);
            result.added += new.len();
            result.removed += old.len();
        }
        result.segments.push(Segment {
            row: result.rows,
            local: new.start,
            remote: old.start,
            local_len: new.len(),
            remote_len: old.len(),
            changed,
        });
        result.rows += old.len().max(new.len());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_replacements_preserve_both_line_numbers() {
        let d = compare("keep\none\ntwo\nend\n", "keep\nthree\nend\nextra\n");
        assert_eq!(d.changes, [1, 4]);
        assert_eq!((d.rows, d.removed, d.added), (5, 2, 2));
        assert_eq!((d.segments[2].local, d.segments[2].remote), (3, 2));
        assert_eq!(compare("a", "a\n").changes, [0]);
        assert!(compare("", "").changes.is_empty());
        let only_local = compare("new\n", "");
        assert_eq!((only_local.added, only_local.removed), (1, 0));
    }
}
