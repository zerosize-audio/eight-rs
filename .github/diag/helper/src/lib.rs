#![allow(clippy::must_use_candidate, clippy::missing_panics_doc)]
pub mod safe_dialog;
// The two ways the synths hold their futures.
#[cfg(target_os = "macos")]
pub fn one(
    slot: std::sync::Arc<std::sync::Mutex<Option<safe_dialog::Pending<Option<rfd::FileHandle>>>>>,
) {
    dispatch2::DispatchQueue::main().exec_async(move || {
        *slot.lock().unwrap() = Some(safe_dialog::open(
            || Box::pin(rfd::AsyncFileDialog::new().set_title("T").pick_file()),
            safe_dialog::Ask::File { title: "T".into() },
            |paths| paths.into_iter().next().map(Into::into),
        ));
    });
}
pub fn many() -> safe_dialog::Pending<Vec<rfd::FileHandle>> {
    safe_dialog::open(
        || {
            Box::pin(async {
                rfd::AsyncFileDialog::new()
                    .pick_files()
                    .await
                    .unwrap_or_default()
            })
        },
        safe_dialog::Ask::Files { title: "T".into() },
        |paths| paths.into_iter().map(Into::into).collect(),
    )
}
pub fn maybe_many() -> safe_dialog::Pending<Option<Vec<rfd::FileHandle>>> {
    safe_dialog::open(
        || Box::pin(rfd::AsyncFileDialog::new().pick_files()),
        safe_dialog::Ask::Files { title: "T".into() },
        |paths| (!paths.is_empty()).then(|| paths.into_iter().map(Into::into).collect()),
    )
}
