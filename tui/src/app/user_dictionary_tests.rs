//! T973: words added to the personal dictionary at the same time each keep
//! their own line.

use crate::app::App;

#[test]
fn words_added_at_the_same_time_each_keep_their_own_line() {
    let words = |w: usize| (0..100).map(move |i| format!("t973w{w}n{i}"));
    std::thread::scope(|scope| {
        for w in 0..8 {
            scope.spawn(move || words(w).for_each(|word| App::persist_user_word(&word).unwrap()));
        }
    });
    let stored = App::load_user_words();
    let missing: Vec<String> = (0..8)
        .flat_map(words)
        .filter(|word| !stored.contains(word))
        .collect();
    assert_eq!(missing, [] as [String; 0]);
}

#[test]
fn a_word_that_cannot_be_written_is_an_error() {
    let blocker =
        vix_fileops::user_dirs::temp_dir().join(format!("vix-dict-{}", std::process::id()));
    std::fs::write(&blocker, "a file, not a folder").unwrap();
    assert!(App::append_word(&blocker.join("words.txt"), "vix").is_err());
    let _ = std::fs::remove_file(blocker);
}
