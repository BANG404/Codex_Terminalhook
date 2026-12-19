pub enum Event {
    Data(usize, Vec<u8>),
    Eof(usize),
    Exited(Option<i32>),
    Error(String),
}

#[cfg(target_os = "macos")]
mod macos;
mod native;

use crate::spec::CommandSpec;

pub enum Backend {
    Native(Box<native::Backend>),
    #[cfg(target_os = "macos")]
    AppServer(Box<macos::Backend>),
}

impl Backend {
    pub async fn spawn(input: &CommandSpec, _through_app_server: bool) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        if _through_app_server {
            return macos::Backend::spawn(input)
                .await
                .map(Box::new)
                .map(Self::AppServer);
        }
        native::Backend::spawn(input)
            .await
            .map(Box::new)
            .map(Self::Native)
    }

    pub fn pid(&self) -> Option<u32> {
        match self {
            Self::Native(backend) => backend.pid(),
            #[cfg(target_os = "macos")]
            Self::AppServer(backend) => backend.pid(),
        }
    }

    pub async fn next(&mut self) -> Option<Event> {
        match self {
            Self::Native(backend) => backend.next().await,
            #[cfg(target_os = "macos")]
            Self::AppServer(backend) => backend.next().await,
        }
    }

    pub async fn finish(self) -> Result<Option<i32>, String> {
        match self {
            Self::Native(backend) => backend.finish().await,
            #[cfg(target_os = "macos")]
            Self::AppServer(backend) => backend.finish().await,
        }
    }
}
