//! Integration tests of `inkterm-app`: one test target (`it`) per crate, one module per former
//! `tests/<file>.rs` (refactor step 1, `docs/specs/refactor-step1.md`, D-R1-2).

mod actor_cpu;
mod actor_e2e;
mod audit_e2e_features;
mod audit_e2e_settings;
mod fall_e2e;
mod hook_guard;
mod hosts_e2e;
mod hotkey_lifecycle;
mod lamp_e2e;
mod lib_api;
mod mark_cpu;
mod mark_e2e;
mod reopen_e2e;
mod session_e2e;
mod settings_e2e;
mod shell_inject_e2e;
mod sidebar_cpu;
mod sidebar_e2e;
mod sidebar_gallery_e2e;
mod snow_e2e;
mod ui_selftest_e2e;
mod vim_defaults;
mod vim_render_e2e;
mod wake_e2e;
mod wanderer_cpu;
mod wanderer_e2e;
mod window_e2e;
