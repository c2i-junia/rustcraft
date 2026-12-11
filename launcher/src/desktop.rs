//! On Linux, a menu entry and an icon for the launcher, put in the user's folders once.

#[cfg(target_os = "linux")]
pub fn install_entry() -> std::io::Result<bool> {
    use std::{fs, path::PathBuf};

    let Some(data) = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    else {
        return Ok(false);
    };
    let exe = std::env::current_exe()?;
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Rustcraft Launcher\n\
         Comment=Install and play the builds of Rustcraft\n\
         Exec=\"{}\"\nIcon=rustcraft-launcher\nCategories=Game;\nTerminal=false\n\
         StartupWMClass=rustcraft-launcher\n",
        exe.display()
    );
    let path = data.join("applications/rustcraft-launcher.desktop");
    if fs::read_to_string(&path).ok().as_deref() == Some(entry.as_str()) {
        return Ok(false);
    }
    let icon = data.join("icons/hicolor/256x256/apps/rustcraft-launcher.png");
    fs::create_dir_all(icon.parent().unwrap())?;
    fs::write(&icon, crate::ui::assets::ICON)?;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, entry)?;
    Ok(true)
}

#[cfg(not(target_os = "linux"))]
pub fn install_entry() -> std::io::Result<bool> {
    Ok(false)
}
