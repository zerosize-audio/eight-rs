#![allow(clippy::must_use_candidate, clippy::missing_panics_doc)]
pub mod mac_dialog;
// The two ways the synths hold their futures.
pub fn one(
    slot: std::sync::Arc<std::sync::Mutex<Option<mac_dialog::Pending<Option<rfd::FileHandle>>>>>,
) {
    dispatch2::DispatchQueue::main().exec_async(move || {
        *slot.lock().unwrap() = Some(mac_dialog::open(
            || Box::pin(rfd::AsyncFileDialog::new().set_title("T").pick_file()),
            mac_dialog::Ask::File { title: "T".into() },
            |paths| paths.into_iter().next().map(Into::into),
        ));
    });
}
pub fn many() -> mac_dialog::Pending<Vec<rfd::FileHandle>> {
    mac_dialog::open(
        || {
            Box::pin(async {
                rfd::AsyncFileDialog::new()
                    .pick_files()
                    .await
                    .unwrap_or_default()
            })
        },
        mac_dialog::Ask::Files { title: "T".into() },
        |paths| paths.into_iter().map(Into::into).collect(),
    )
}
