fn main() {
    // En az yetki: ön yüz yalnız bu uygulama komutlarını çağırabilir; her biri
    // `capabilities/main.json` içinde açıkça izinlidir.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_agent_state",
            "refresh_agent",
            "get_app_mode",
            "parent_get_policy",
            "parent_preview_policy",
            "parent_save_policy",
            "pairing_status",
            "pairing_start",
            "pairing_cancel",
            "recovery_start",
            "parent_approve_ownership",
        ]),
    ))
    .expect("tauri-build failed");
}
