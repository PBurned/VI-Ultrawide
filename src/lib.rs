//! GTA VI ultrawide mod for any VIctory build: drop this dxgi.dll next to victory.exe.
//! Options (uw-options.ini, created on first start): res_x/res_y, borderless_fullscreen, fov_scale. Anything left
//! empty has no effect. Linux/Proton needs WINEDLLOVERRIDES=dxgi=n,b ; Windows needs nothing.
#![allow(unsafe_code)]
mod letterbox;
mod lmb;
mod options;
mod patches;
mod proxy;
mod scope;
mod sys;
mod tiles;
mod ui_box;
#[cfg(feature = "vpad")]
mod vpad;
mod window;

use std::ffi::c_void;

use sys::{SetEnvironmentVariableW, wide};

fn set_env(k: &str, v: &str) {
    unsafe { SetEnvironmentVariableW(wide(k).as_ptr(), wide(v).as_ptr()) };
}

/// Warn early if Wine loaded its builtin d3d12.dll instead of vkd3d-proton (e.g. WINEDLLOVERRIDES=dxgi=n,b in run.conf).
fn check_wine_d3d12() {
    let wine = unsafe {
        let ntdll = sys::GetModuleHandleW(wide("ntdll.dll").as_ptr());
        !ntdll.is_null() && !sys::GetProcAddress(ntdll, b"wine_get_version\0".as_ptr()).is_null()
    };
    if !wine { return }
    let builtin_d3d12 = unsafe {
        let d3d12 = sys::GetModuleHandleW(wide("d3d12.dll").as_ptr());
        !d3d12.is_null() && !sys::GetProcAddress(d3d12, b"D3D12CoreCreateLayeredDevice\0".as_ptr()).is_null()
    };
    if !builtin_d3d12 { return }
    let ovr = std::env::var("WINEDLLOVERRIDES").unwrap_or_default();
    let lower = ovr.to_ascii_lowercase();
    if lower.contains("dxgi") && !lower.contains("d3d12") {
        eprintln!("uw: warning: Wine loaded builtin d3d12.dll instead of vkd3d-proton because WINEDLLOVERRIDES ({ovr}) lacks d3d12,d3d12core=n");
        eprintln!("uw: warning: if you put WINEDLLOVERRIDES=dxgi=n,b in run.conf, remove it (VIctory-xmem already sets dxgi=n) or keep d3d12,d3d12core=n");
    } else {
        eprintln!("uw: warning: Wine loaded builtin d3d12.dll instead of vkd3d-proton (check WINEDLLOVERRIDES includes d3d12,d3d12core=n)");
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_h: *mut c_void, reason: u32, _r: *mut c_void) -> i32 {
    if reason == 1 {
        check_wine_d3d12();
        #[cfg(feature = "vpad")]
        std::thread::spawn(vpad::install);
        let o = options::options();
        if let Some(base) = patches::native_game() {
            // The process is the game itself (Darner's and Tequila's native versions): the host makes the picture wide and
            // refuses to start if its own places were changed, so only what it lacks is added, before the game runs.
            lmb::widen_or_say(base, &o); // LMB's interface is 16:9 whatever the screen: widened unless all of it is to be 16:9
            patches::ui_box_or_say(base, &o);
            patches::safe_zone_or_say(base, &o);
            patches::scope_or_say(base, &o);
            letterbox::remove_or_say(base, &o);
            return 1;
        }
        if patches::host_is_wide() {
            if o.ui_16x9 || o.scope_16x9 || o.disable_letterbox || patches::safezone_wanted(&o) { std::thread::spawn(move || patches::memory_patcher(o, false)); }
            return 1;
        }
        patches::restore_exe();
        if let Some((w, h)) = o.res {
            set_env("VICTORY_DISPLAY_MODE", &format!("{w}x{h}")); // read by VIctory forks that have a display mode
            set_env("VICTORY_NATIVE_1440P", "0");
            set_env("VICTORY_RENDER_1080P", "0");
        }
        if o.disable_upscaling == options::DisableUpscaling::Full {
            for (var, label) in [("VICTORY_FSR_4K", "FSR"), ("VICTORY_FSR_PATH", "FSR"), ("VICTORY_DLSS", "DLSS")] {
                if let Ok(v) = std::env::var(var) && !v.is_empty() && v != "0" {
                    eprintln!("uw: disable_upscaling = full: detected {label} ({var}={v}), overriding to 0");
                }
                set_env(var, "0");
            }
        }
        if o.disable_upscaling != options::DisableUpscaling::Off {
            // A fork's host may render the title's frames itself (VIctory-xmem's upscaler defaults to 2/3 of the
            // output, whatever the title's own scale is patched to): ask it for a native render too.
            if let Ok(v) = std::env::var("VICTORY_RENDER_SCALE") && v.trim() != "1" {
                eprintln!("uw: disable_upscaling = {}: VICTORY_RENDER_SCALE={v} overridden to 1", match o.disable_upscaling {
                    options::DisableUpscaling::Game => "game",
                    _ => "full",
                });
            }
            set_env("VICTORY_RENDER_SCALE", "1");
        }
        if patches::wanted(&o) {
            set_env("VICTORY_NO_UW", "1"); // a build with its own ultrawide module stands aside
            let o2 = o.clone();
            std::thread::spawn(move || patches::memory_patcher(o2, true));
        } else if o.ui_16x9 || o.scope_16x9 || o.disable_letterbox {
            let o2 = o.clone();
            std::thread::spawn(move || patches::memory_patcher(o2, false));
        }
        if o.borderless != options::Borderless::Off {
            let (mode, res) = (o.borderless, o.res);
            std::thread::spawn(move || window::borderless_watcher(mode, res));
        }
    }
    1
}
