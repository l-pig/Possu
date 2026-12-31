use super::*;

#[test]
fn migrate_once_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let legacy = root.join("preferences.txt");
    let text = "keep=true\r\ntheme=2\r\nkey=0|\r\nkey=7|Alt+S\r\nkey=8|Ctrl+F9\r\noff=1\r\ndirect=F7|C:/测试=1.exe\r\ndirect=F6|D:/Files\r\nextra=D:/媒体\r\nextra=C:/Data\r\ndisabled=C:/Data\r\nrule=*.tmp\r\nrule=*/foo=bar/*\r\n";
    fs::write(&legacy, text).unwrap();
    assert_eq!(shortcut(root, 8).unwrap().as_deref(), Some("Ctrl+F9"));
    assert!(!root.join("data").exists());
    let mut profile = Profile::load(root).unwrap();
    assert_eq!(profile, Profile::legacy(text));
    assert_eq!(profile.keys[0].as_deref(), Some(""));
    assert!(profile.disabled_keys[1]);
    assert_eq!(profile.direct[0].1, PathBuf::from("C:/测试=1.exe"));
    assert_eq!(profile.rules, ["*.tmp", "*/foo=bar/*"]);
    assert_eq!(profile.settings["theme"], "2");
    profile.keys[8] = Some("Alt+F8".into());
    profile.settings.insert("theme".into(), "1".into());
    profile.rules.remove(0);
    profile.direct.reverse();
    profile.disabled.clear();
    profile.save(root).unwrap();
    assert_eq!(fs::read_to_string(legacy).unwrap(), text);
    assert_eq!(shortcut(root, 8).unwrap().as_deref(), Some("Alt+F8"));
    assert_eq!(Profile::load(root).unwrap(), profile);
}

#[test]
fn failed_import_retries_without_losing_original() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let old = root.join("preferences.txt");
    fs::write(&old, [0xff]).unwrap();
    assert!(Profile::load(root).is_err());
    assert_eq!(fs::read(&old).unwrap(), [0xff]);
    fs::write(&old, "theme=1").unwrap();
    assert_eq!(Profile::load(root).unwrap().settings["theme"], "1");
}

#[test]
fn failed_save_rolls_back_every_table() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let initial = Profile::load(root).unwrap();
    let db = open(root).unwrap();
    db.execute_batch("CREATE TRIGGER reject_rule BEFORE INSERT ON exclude_rules BEGIN SELECT RAISE(ABORT,'failed'); END;").unwrap();
    assert!(
        Profile::legacy("theme=2\nkey=1|F2\nextra=A\nrule=*")
            .save(root)
            .is_err()
    );
    assert_eq!(Profile::load(root).unwrap(), initial);
    assert!(!root.join("preferences.txt").exists());
}

#[test]
fn busy_or_newer_database_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let db = open(root).unwrap();
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(Profile::load(root).is_err());
    db.execute_batch("ROLLBACK; PRAGMA user_version=42")
        .unwrap();
    assert!(Profile::load(root).is_err());
    assert!(!initialized(&db).unwrap());
}
