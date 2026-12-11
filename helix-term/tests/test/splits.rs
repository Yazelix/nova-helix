use super::*;

use helix_stdx::path;

#[tokio::test(flavor = "multi_thread")]
async fn test_split_write_quit_all() -> anyhow::Result<()> {
    let mut file1 = tempfile::NamedTempFile::new()?;
    let mut file2 = tempfile::NamedTempFile::new()?;
    let mut file3 = tempfile::NamedTempFile::new()?;

    let mut app = helpers::AppBuilder::new()
        .with_file(file1.path(), None)
        .build()?;

    test_key_sequences(
        &mut app,
        vec![
            (
                Some(&format!(
                    "ihello1<esc>:sp<ret>:o {}<ret>ihello2<esc>:sp<ret>:o {}<ret>ihello3<esc>",
                    file2.path().to_string_lossy(),
                    file3.path().to_string_lossy()
                )),
                Some(&|app| {
                    let docs: Vec<_> = app.editor.documents().collect();
                    assert_eq!(3, docs.len());

                    let doc1 = docs
                        .iter()
                        .find(|doc| doc.path().unwrap() == &path::normalize(file1.path()))
                        .unwrap();

                    assert_eq!("hello1", doc1.text().to_string());

                    let doc2 = docs
                        .iter()
                        .find(|doc| doc.path().unwrap() == &path::normalize(file2.path()))
                        .unwrap();

                    assert_eq!("hello2", doc2.text().to_string());

                    let doc3 = docs
                        .iter()
                        .find(|doc| doc.path().unwrap() == &path::normalize(file3.path()))
                        .unwrap();

                    assert_eq!("hello3", doc3.text().to_string());

                    helpers::assert_status_not_error(&app.editor);
                    assert_eq!(3, app.editor.tree.views().count());
                }),
            ),
            (
                Some(":wqa<ret>"),
                Some(&|app| {
                    helpers::assert_status_not_error(&app.editor);
                    assert_eq!(0, app.editor.tree.views().count());
                }),
            ),
        ],
        true,
    )
    .await?;

    helpers::assert_file_has_content(&mut file1, &LineFeedHandling::Native.apply("hello1"))?;
    helpers::assert_file_has_content(&mut file2, &LineFeedHandling::Native.apply("hello2"))?;
    helpers::assert_file_has_content(&mut file3, &LineFeedHandling::Native.apply("hello3"))?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn test_split_write_quit_same_file() -> anyhow::Result<()> {
    let mut file = tempfile::NamedTempFile::new()?;
    let mut app = helpers::AppBuilder::new()
        .with_file(file.path(), None)
        .build()?;

    test_key_sequences(
        &mut app,
        vec![
            (
                Some("O<esc>ihello<esc>:sp<ret>ogoodbye<esc>"),
                Some(&|app| {
                    assert_eq!(2, app.editor.tree.views().count());
                    helpers::assert_status_not_error(&app.editor);

                    let mut docs: Vec<_> = app.editor.documents().collect();
                    assert_eq!(1, docs.len());

                    let doc = docs.pop().unwrap();

                    assert_eq!(
                        LineFeedHandling::Native.apply("hello\ngoodbye"),
                        doc.text().to_string()
                    );

                    assert!(doc.is_modified());
                }),
            ),
            (
                Some(":wq<ret>"),
                Some(&|app| {
                    helpers::assert_status_not_error(&app.editor);
                    assert_eq!(1, app.editor.tree.views().count());

                    let mut docs: Vec<_> = app.editor.documents().collect();
                    assert_eq!(1, docs.len());

                    let doc = docs.pop().unwrap();

                    assert_eq!(
                        LineFeedHandling::Native.apply("hello\ngoodbye"),
                        doc.text().to_string()
                    );

                    assert!(!doc.is_modified());
                }),
            ),
        ],
        false,
    )
    .await?;

    helpers::assert_file_has_content(&mut file, &LineFeedHandling::Native.apply("hello\ngoodbye"))?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn test_changes_in_splits_apply_to_all_views() -> anyhow::Result<()> {
    // See <https://github.com/helix-editor/helix/issues/4732>.
    // Transactions must be applied to any view that has the changed document open.
    // This sequence would panic since the jumplist entry would be modified in one
    // window but not the other. Attempting to update the changelist in the other
    // window would cause a panic since it would point outside of the document.

    // The key sequence here:
    // * <C-w>v       Create a vertical split of the current buffer.
    //                Both views look at the same doc.
    // * [<space>     Add a line ending to the beginning of the document.
    //                The cursor is now at line 2 in window 2.
    // * <C-s>        Save that selection to the jumplist in window 2.
    // * <C-w>w       Switch to window 1.
    // * kd           Delete line 1 in window 1.
    // * <C-w>q       Close window 1, focusing window 2.
    // * d            Delete line 1 in window 2.
    //
    // This panicked in the past because the jumplist entry on line 2 of window 2
    // was not updated and after the `kd` step, pointed outside of the document.
    test((
        "#[|]#",
        "<C-w>v[<space><C-s><C-w>wkd<C-w>qd",
        "#[|]#",
        LineFeedHandling::AsIs,
    ))
    .await?;

    // Transactions are applied to the views for windows lazily when they are focused.
    // This case panics if the transactions and inversions are not applied in the
    // correct order as we switch between windows.
    test((
        "#[|]#",
        "[<space>[<space>[<space><C-w>vuuu<C-w>wUUU<C-w>quuu",
        "#[|]#",
        LineFeedHandling::AsIs,
    ))
    .await?;

    // See <https://github.com/helix-editor/helix/issues/4957>.
    // This sequence undoes part of the history and then adds new changes, creating a
    // new branch in the history tree. `View::sync_changes` applies transactions down
    // and up to the lowest common ancestor in the path between old and new revision
    // numbers. If we apply these up/down transactions in the wrong order, this case
    // panics.
    // The key sequence:
    // * 3[<space>    Create three empty lines so we are at the end of the document.
    // * <C-w>v<C-s>  Create a split and save that point at the end of the document
    //                in the jumplist.
    // * <C-w>w       Switch back to the first window.
    // * uu           Undo twice (not three times which would bring us back to the
    //                root of the tree).
    // * 3[<space>    Create three empty lines. Now the end of the document is past
    //                where it was on step 1.
    // * <C-w>q       Close window 1, focusing window 2 and causing a sync. This step
    //                panics if we don't apply in the right order.
    // * %d           Clean up the buffer.
    test((
        "#[|]#",
        "3[<space><C-w>v<C-s><C-w>wuu3[<space><C-w>q%d",
        "#[|]#",
        LineFeedHandling::AsIs,
    ))
    .await?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn test_changes_in_splits_jumplist_sync() -> anyhow::Result<()> {
    // See <https://github.com/helix-editor/helix/issues/9833>
    // When jumping backwards (<C-o>) switches between two documents, we need to
    // ensure that the current view has been synced with all changes to the
    // document that occurred since the last time the view focused this document.
    // If the view isn't synced then this case panics since we try to form a
    // selection on "test" (which was deleted in the other view).
    test((
        "#[test|]#",
        "<C-w>sgf<C-w>wd<C-w>w<C-o><C-w>qd",
        "#[|]#",
        LineFeedHandling::AsIs,
    ))
    .await?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn test_reload_all_with_split_jumplist() -> anyhow::Result<()> {
    // See reproduction from <https://github.com/helix-editor/helix/issues/9830>
    //
    // The key sequence:
    // * <C-w>s   Horizontal split: two views on the same document.
    // * ]<space> Add an empty line below, growing the document.
    // * %        Select the whole document.
    // * 2G       Go to line 2. `goto_line` calls `push_jump`, recording a jump
    //            whose selection is valid at the *current* (grown) revision.
    // * ms/      Surround-add `/`, growing the document again.
    // * :rla     reload-all: re-reads the file from disk (shrinking the buffer
    //            back to its original contents) but only syncs the first view of
    //            each document, leaving the other split's `doc_revisions` stale.
    // * %J       Select-all and join, forcing a sync of the stale view.
    //
    // On the unfixed code the jumplist entry recorded by `2G` is left ahead of
    // the stale view's `doc_revisions`; once that view is synced, the entry is
    // mapped through a changeset whose pre-image predates it and
    // `ChangeSet::update_positions` panics.
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new()?;
    // `:reload-all` re-reads from disk, so the file must have on-disk contents
    // for the reload to shrink the (grown) buffer back down.
    file.write_all(b"line1\nline2\nline3\n")?;
    file.flush()?;

    let mut app = helpers::AppBuilder::new()
        .with_file(file.path(), None)
        .build()?;

    test_key_sequence(
        &mut app,
        // The trailing `<C-w>q` closes the split so a single window remains for
        // the harness's automatic `:q!` teardown. It also exercises the sync
        // that runs when a window is closed.
        Some("<C-w>s]<space>%2Gms/:rla<ret>%J<C-w>q"),
        Some(&|app| {
            helpers::assert_status_not_error(&app.editor);
        }),
        false,
    )
    .await?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_reload_on_focus_gained() -> anyhow::Result<()> {
    use helix_core::{diagnostic::Severity, Selection, Transaction};
    use helix_view::{doc_mut, editor::Action, view_mut};
    use std::time::{Duration, SystemTime};

    let (old, new) = ("one\ntwo\nthree\n", "zero\none\ntwo\nthree\n");
    let disk = |i: usize| if i == 4 { old } else { new };
    let set_file = |path: &std::path::Path, text: &str, mtime| -> std::io::Result<()> {
        std::fs::write(path, text)?;
        std::fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(mtime)
    };
    for enabled in [true, false] {
        // 0 is shown and 1 hidden; 2 has a committed unsaved edit and 3, shown in a split, one
        // pending in Insert mode; 4 is only touched; 5 is replaced by an older-mtime version.
        let files = (0..6)
            .map(|_| tempfile::NamedTempFile::new())
            .collect::<Result<Vec<_>, _>>()?;
        let mut config = helpers::test_config();
        config.editor.auto_reload.focus_gained = enabled;
        let mut builder = helpers::AppBuilder::new().with_config(config);
        for file in &files {
            std::fs::write(file.path(), old)?;
            builder = builder.with_file(file.path(), None);
        }
        let mut app = builder.build()?;
        let view = app.editor.tree.focus;
        let editor = &mut app.editor;
        let ids: Vec<_> = (files.iter())
            .map(|file| editor.document_id_by_path(&path::canonicalize(file.path())))
            .collect::<Option<_>>()
            .unwrap();
        doc_mut!(editor, &ids[0]).set_selection(view, Selection::point(8));
        let doc = doc_mut!(editor, &ids[2]);
        let insert = Transaction::insert(doc.text(), &Selection::point(0), "x".into());
        doc.apply(&insert, view);
        doc.append_changes_to_history(view_mut!(editor, view));
        editor.switch(ids[3], Action::VerticalSplit);
        let revisions: Vec<_> = (ids.iter())
            .map(|id| doc_mut!(editor, id).get_current_revision())
            .collect();
        // Explicit mtimes keep each change visible on coarse-timestamp filesystems.
        let now = SystemTime::now();
        let (earlier, later) = (now - Duration::from_secs(60), now + Duration::from_secs(2));
        for (i, file) in files.iter().enumerate() {
            set_file(file.path(), disk(i), if i == 5 { earlier } else { later })?;
        }
        let events = helpers::key_events("ix")?.into_iter();
        helpers::run_events_until_idle(&mut app, events.chain([helpers::FOCUS_GAINED])).await;

        let editor = &mut app.editor;
        let warning = editor
            .get_status()
            .map(|(text, sev)| (text.to_string(), *sev));
        let clean = if enabled { new } else { old };
        let dirty = format!("x{old}");
        let rows = [clean, clean, dirty.as_str(), &dirty, old, clean];
        for (i, want) in rows.into_iter().enumerate() {
            let (doc, path) = (doc_mut!(editor, &ids[i]), files[i].path());
            let reloaded = enabled && want != dirty;
            assert_eq!(doc.text().to_string(), want, "row {i}");
            assert_eq!(doc.is_modified(), want == dirty, "row {i}");
            // Only a reload that changed text adds history; dirty rows leave the disk alone.
            let revised = doc.get_current_revision() != revisions[i];
            assert_eq!(revised, reloaded && want == new, "row {i}");
            assert_eq!(std::fs::read_to_string(path)?, disk(i), "row {i}");
            let stamped = doc.last_saved_time() == path.metadata()?.modified()?;
            assert_eq!(stamped, reloaded, "row {i}");
            let name = path.file_name().unwrap().to_string_lossy();
            let named = warning
                .as_ref()
                .is_some_and(|(text, sev)| *sev == Severity::Warning && text.contains(&*name));
            assert_eq!(named, enabled && want == dirty, "{warning:?}");
        }
        let shown = &editor.documents[&ids[0]];
        let cursor = shown
            .selection(view)
            .primary()
            .cursor(shown.text().slice(..));
        assert_eq!(
            cursor,
            if enabled { 13 } else { 8 },
            "cursor stays on `three`"
        );

        // Plain `:w` of 5 keeps the replacement, and a focus gain while that save is in
        // flight leaves 1 alone.
        editor.save::<std::path::PathBuf>(ids[5], None, false)?;
        set_file(files[1].path(), "newer\n", later + Duration::from_secs(2))?;
        helpers::run_events_until_idle(&mut app, [helpers::FOCUS_GAINED]).await;
        assert_eq!(std::fs::read_to_string(files[5].path())?, new);
        assert_eq!(app.editor.documents[&ids[1]].text().to_string(), clean);
        test_key_sequence(&mut app, Some("<esc>:qa!<ret>"), None, true).await?;
    }
    Ok(())
}
