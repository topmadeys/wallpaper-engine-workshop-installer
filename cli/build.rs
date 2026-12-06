//! Embeds the application icon into the Windows executable.

fn main() {
    #[cfg(windows)]
    embed_resource::compile("icon.rc", embed_resource::NONE);
}
