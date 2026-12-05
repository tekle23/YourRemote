mod engine;
mod identity;
mod system;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(engine::transport::HostSessions::default())
        .invoke_handler(tauri::generate_handler![
            identity::get_device_identity,
            system::get_system_info,
            system::secure_store_set,
            system::secure_store_get,
            system::secure_store_delete,
            engine::windows::engine_monitors,
            engine::windows::capture_probe,
            engine::windows::encoder_probe,
            engine::transport::webrtc_start_host,
            engine::transport::webrtc_add_host_candidate,
            engine::transport::webrtc_restart_host,
            engine::transport::webrtc_set_host_input,
            engine::transport::webrtc_set_host_monitor,
            engine::transport::inject_remote_input,
            engine::transport::webrtc_close_host,
        ])
        .run(tauri::generate_context!())
        .expect("error while running YourRemote");
}
