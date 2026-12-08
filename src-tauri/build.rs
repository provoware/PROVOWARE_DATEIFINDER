// Explicit application command ACL: new windows must not inherit filesystem commands.
fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "start_search",
                "cancel_search",
                "platform_capabilities",
                "process_resources",
                "pick_search_root",
                "inspect_saved_root",
                "restore_saved_root",
                "open_file",
                "reveal_file",
                "preview_text",
                "preview_image",
                "export_results",
                "append_quick_note",
                "import_search_presets",
                "export_search_presets",
                "execute_file_action",
                "recover_trashed_copy",
                "cancel_file_action",
                "open_results_window",
                "request_results_page",
                "respond_results_page",
            ]),
        ),
    )
    .expect("DateiFinder command permissions could not be generated");
}
