// Embeds the Windows application manifest: Windows 10/11 compatibility (needed
// for layered child windows) and per-monitor DPI awareness.
use embed_manifest::manifest::{DpiAwareness, SupportedOS};
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(
            new_manifest("KeyboardWallpaper")
                .supported_os(SupportedOS::Windows10..)
                .dpi_awareness(DpiAwareness::PerMonitorV2Only),
        )
        .expect("unable to embed the manifest");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
