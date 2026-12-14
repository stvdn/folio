//! Embeds the app icon into folio.exe so Explorer, shortcuts and the taskbar show the Folio logo.

use embed_resource::CompilationResult;

fn main() {
    println!("cargo:rerun-if-changed=folio.rc");
    println!("cargo:rerun-if-changed=assets/folio.ico");
    match embed_resource::compile("folio.rc", embed_resource::NONE) {
        CompilationResult::Ok | CompilationResult::NotWindows => {}
        // No resource compiler (e.g. no Windows SDK): still build, just without the exe icon.
        CompilationResult::NotAttempted(why) => {
            println!("cargo:warning=folio.exe built without its icon: {why}");
        }
        CompilationResult::Failed(why) => {
            panic!("failed to embed the Windows icon resource: {why}")
        }
    }
}
