use soundgiraffe::undo::{UndoEntry, UndoManager};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[test]
fn push_undo_redo_restores_exact_states() {
    let mut history = UndoManager::new(10);
    let mut state = "empty".to_string();

    history.push("load intro", state.clone());
    state = "intro".into();
    history.push("edit verse", state.clone());
    state = "verse".into();
    history.push("edit chorus", state.clone());
    state = "chorus".into();

    assert!(history.can_undo());
    assert!(!history.can_redo());
    assert_eq!(history.undo_label(), Some("edit chorus"));
    assert_eq!(history.redo_label(), None);
    assert_eq!(
        history.diff_labels(),
        ["load intro", "edit verse", "edit chorus"]
    );

    let entry = history.undo(state).unwrap();
    assert_eq!(entry.label, "edit chorus");
    assert_eq!(entry.state, "verse");
    state = entry.state;
    assert_eq!(history.undo_label(), Some("edit verse"));
    assert_eq!(history.redo_label(), Some("edit chorus"));

    let entry = history.undo(state).unwrap();
    assert_eq!(entry.label, "edit verse");
    assert_eq!(entry.state, "intro");
    state = entry.state;

    let entry = history.redo(state).unwrap();
    assert_eq!(entry.label, "edit verse");
    assert_eq!(entry.state, "verse");
    state = entry.state;

    let entry = history.redo(state).unwrap();
    assert_eq!(entry.label, "edit chorus");
    state = entry.state;
    assert_eq!(state, "chorus");
    assert!(history.can_undo());
    assert!(!history.can_redo());
    assert_eq!(
        history.diff_labels(),
        ["load intro", "edit verse", "edit chorus"]
    );
    assert!(history.redo(state).is_none());
}

#[test]
fn pushing_after_undo_clears_redo_branch() {
    let mut history = UndoManager::new(10);
    history.push("first", "s0");
    history.push("second", "s1");
    history.push("third", "s2");

    let undone = history.undo("s3").unwrap();
    assert_eq!(undone.state, "s2");
    let undone = history.undo(undone.state).unwrap();
    assert_eq!(undone.state, "s1");
    assert!(history.can_redo());
    assert_eq!(history.redo_label(), Some("second"));

    history.push("branch", undone.state);
    assert!(!history.can_redo());
    assert_eq!(history.redo_label(), None);
    assert_eq!(history.redo("s1"), None);
    assert_eq!(history.diff_labels(), ["first", "branch"]);
    assert_eq!(history.undo("s1").unwrap().state, "s1");
    assert_eq!(history.undo("s1").unwrap().state, "s0");
    assert!(!history.can_undo());
}

#[test]
fn capacity_eviction_keeps_newest_entries() {
    let mut history = UndoManager::new(2);
    history.push("edit 1", "s0");
    history.push("edit 2", "s1");
    history.push("edit 3", "s2");

    assert_eq!(history.len(), 2);
    assert_eq!(history.diff_labels(), ["edit 2", "edit 3"]);
    assert_eq!(history.undo_label(), Some("edit 3"));

    let entry = history.undo("s3").unwrap();
    assert_eq!(entry.state, "s2");
    let entry = history.undo(entry.state).unwrap();
    assert_eq!(entry.state, "s1");
    assert_eq!(history.undo(entry.state), None);
    assert!(!history.can_undo());
    assert!(history.can_redo());
    assert_eq!(history.len(), 2);

    let entry = history.redo("s1").unwrap();
    assert_eq!(entry.state, "s2");
    let entry = history.redo(entry.state).unwrap();
    assert_eq!(entry.state, "s3");
    assert_eq!(history.len(), 2);
}

#[test]
fn zero_limit_retains_nothing() {
    let mut history = UndoManager::new(0);
    history.push("ignored", 42);
    assert!(history.is_empty());
    assert_eq!(history.len(), 0);
    assert!(!history.can_undo());
    assert_eq!(history.undo(43), None);
}

#[test]
fn empty_manager_returns_none() {
    let mut history: UndoManager<String> = UndoManager::new(8);
    assert!(!history.can_undo());
    assert!(!history.can_redo());
    assert_eq!(history.undo_label(), None);
    assert_eq!(history.redo_label(), None);
    assert_eq!(history.undo(String::from("current")), None);
    assert_eq!(history.redo(String::from("current")), None);
    assert!(history.diff_labels().is_empty());
    assert!(history.is_empty());
    assert_eq!(history.len(), 0);
    history.clear();
    assert!(history.is_empty());
}

#[test]
fn labels_and_timestamps_survive_undo_redo_round_trip() {
    let before = now_ms();
    let mut history = UndoManager::default();
    history.push("rename", vec![1u32, 2, 3]);
    let after = now_ms();
    assert_eq!(history.diff_labels(), ["rename"]);

    let undone = history.undo(vec![9u32]).unwrap();
    assert_eq!(undone.label, "rename");
    assert_eq!(undone.state, vec![1, 2, 3]);
    assert!((before..=after).contains(&undone.timestamp_ms));

    let redone = history.redo(undone.state.clone()).unwrap();
    assert_eq!(redone.label, "rename");
    assert_eq!(redone.state, vec![9]);
    assert_eq!(redone.timestamp_ms, undone.timestamp_ms);

    let undone_again = history.undo(redone.state.clone()).unwrap();
    assert_eq!(undone_again.label, "rename");
    assert_eq!(undone_again.state, vec![1, 2, 3]);
    assert_eq!(undone_again.timestamp_ms, undone.timestamp_ms);
    assert_eq!(history.redo_label(), Some("rename"));
    assert!(history.diff_labels().is_empty());
}

#[test]
fn clear_and_snapshot_types() {
    let mut strings = UndoManager::<String>::new(4);
    strings.push("a", String::from("old"));
    assert_eq!(strings.len(), 1);
    assert!(!strings.is_empty());
    strings.clear();
    assert!(strings.is_empty());
    assert!(strings.diff_labels().is_empty());

    let mut lists = UndoManager::<Vec<u32>>::new(4);
    lists.push("add track", vec![1, 2]);
    lists.push("remove track", vec![1, 2, 3]);
    let restored = lists.undo(vec![1, 2, 3, 4]).unwrap();
    assert_eq!(
        restored,
        UndoEntry {
            label: "remove track".into(),
            state: vec![1, 2, 3],
            timestamp_ms: restored.timestamp_ms,
        }
    );
    assert_eq!(lists.diff_labels(), ["add track"]);
    assert_eq!(lists.len(), 2);
}
