//! Самоустановка: копия exe, ярлыки и запись в «Приложениях» Windows.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};

const EXE: &str = "mc-launcher-rs.exe";
const MARKER: &str = "installed.marker";

// Пути передаются через переменные окружения, чтобы не экранировать их в скрипте.
const INSTALL: &str = r#"
$ErrorActionPreference = 'Stop'
$shell = New-Object -ComObject WScript.Shell
$places = @()
if ($env:MCL_START -eq '1') { $places += [Environment]::GetFolderPath('Programs') }
if ($env:MCL_DESKTOP -eq '1') { $places += [Environment]::GetFolderPath('DesktopDirectory') }
foreach ($place in $places) {
    $link = $shell.CreateShortcut((Join-Path $place 'MC Launcher.lnk'))
    $link.TargetPath = $env:MCL_TARGET
    $link.WorkingDirectory = $env:MCL_DIR
    $link.Save()
}
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MCLauncherRs'
New-Item -Path $key -Force | Out-Null
Set-ItemProperty $key DisplayName 'MC Launcher'
Set-ItemProperty $key DisplayVersion $env:MCL_VERSION
Set-ItemProperty $key DisplayIcon $env:MCL_TARGET
Set-ItemProperty $key InstallLocation $env:MCL_DIR
Set-ItemProperty $key UninstallString ('"' + $env:MCL_TARGET + '" --uninstall')
"#;

// Удаляются только свои файлы: в выбранной папке может лежать чужое.
const UNINSTALL: &str = r#"
$shell = New-Object -ComObject WScript.Shell
foreach ($name in 'Programs', 'DesktopDirectory') {
    $path = Join-Path ([Environment]::GetFolderPath($name)) 'MC Launcher.lnk'
    if ((Test-Path -LiteralPath $path) -and $shell.CreateShortcut($path).TargetPath -eq $env:MCL_TARGET) {
        Remove-Item -LiteralPath $path
    }
}
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MCLauncherRs' -ErrorAction SilentlyContinue
Start-Sleep -Seconds 3
Remove-Item -LiteralPath $env:MCL_TARGET, $env:MCL_MARKER -ErrorAction SilentlyContinue
if (-not (Get-ChildItem -LiteralPath $env:MCL_DIR -Force)) { Remove-Item -LiteralPath $env:MCL_DIR }
"#;

pub fn default_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("Programs").join("MC Launcher"))
        .unwrap_or_else(|| crate::config::app_dir().join("app"))
}

pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name(MARKER).is_file())
}

fn powershell(script: &str, dir: &Path) -> Command {
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("MCL_DIR", dir)
        .env("MCL_TARGET", dir.join(EXE))
        .env("MCL_MARKER", dir.join(MARKER))
        .env("MCL_VERSION", env!("CARGO_PKG_VERSION"));
    crate::java::hide_console(&mut command);
    command
}

/// Возвращает путь к установленному exe.
pub fn install(dir: &Path, start_menu: bool, desktop: bool) -> Result<PathBuf> {
    if !cfg!(windows) {
        bail!("установка поддерживается только в Windows");
    }
    if !dir.is_absolute() {
        bail!("нужен полный путь к папке");
    }
    std::fs::create_dir_all(dir).with_context(|| format!("создание {}", dir.display()))?;
    let source = std::env::current_exe()?;
    let target = dir.join(EXE);
    let same = target
        .canonicalize()
        .is_ok_and(|t| source.canonicalize().is_ok_and(|s| s == t));
    if !same {
        std::fs::copy(&source, &target)
            .context("не удалось скопировать exe (лаунчер из этой папки запущен?)")?;
    }
    std::fs::write(dir.join(MARKER), env!("CARGO_PKG_VERSION"))?;
    let flag = |on: bool| if on { "1" } else { "0" };
    let output = powershell(INSTALL, dir)
        .env("MCL_START", flag(start_menu))
        .env("MCL_DESKTOP", flag(desktop))
        .output()
        .context("не удалось запустить PowerShell")?;
    if !output.status.success() {
        bail!(
            "не удалось создать ярлыки: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(target)
}

/// Запускает удаление; после этого лаунчер должен сразу закрыться.
pub fn uninstall() -> Result<()> {
    if !is_installed() {
        bail!("эта копия лаунчера не установлена");
    }
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("нет папки установки")?;
    powershell(UNINSTALL, dir)
        // Иначе PowerShell держит папку и её не удалить.
        .current_dir(std::env::temp_dir())
        .spawn()
        .context("не удалось запустить PowerShell")?;
    Ok(())
}

pub fn confirm_uninstall() -> bool {
    rfd::MessageDialog::new()
        .set_title("MC Launcher")
        .set_description("Удалить лаунчер? Миры, моды и настройки останутся.")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}
