use std::env;
use std::path::PathBuf;

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn config_file_path() -> PathBuf {
    #[cfg(windows)]
    {
        let base = env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"));
        return base.join("SafeFold").join("config.toml");
    }
    #[cfg(not(windows))]
    {
        let base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"));
        base.join("safefold").join("config.toml")
    }
}

pub fn state_db_path() -> PathBuf {
    #[cfg(windows)]
    {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"));
        return base.join("SafeFold").join("state.db");
    }
    #[cfg(not(windows))]
    {
        let base = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local").join("state"));
        base.join("safefold").join("state.db")
    }
}

pub fn ipc_socket_path() -> PathBuf {
    #[cfg(windows)]
    {
        return PathBuf::from(r"\\.\pipe\safefold");
    }
    #[cfg(not(windows))]
    {
        let base = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("safefold").join("daemon.sock")
    }
}
