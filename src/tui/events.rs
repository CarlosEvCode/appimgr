use crossterm::event::{Event as CrosstermEvent, KeyEvent};
use futures::StreamExt;
use std::time::Duration;
use tokio::sync::mpsc;

pub enum AppEvent {
    Input(KeyEvent),
    Tick,
    UpdateProgress {
        downloaded: u64,
        total: u64,
        msg: String,
        pct: u16,
    },
    UpdateFinished {
        success: bool,
        message: String,
    },
    UpdateCheckResult {
        slug: String,
        update_available: bool,
        latest_version: String,
    },
    RepositoryCatalog {
        request_id: u64,
        result: Result<Vec<crate::engine::updater::RepoAppImage>, String>,
    },
    RepositoryDownloaded {
        request_id: u64,
        result: Result<
            (
                std::path::PathBuf,
                std::path::PathBuf,
                String,
                String,
                String,
                bool,
            ),
            String,
        >,
    },
}

pub struct EventHandler {
    pub rx: mpsc::UnboundedReceiver<AppEvent>,
    pub tx: mpsc::UnboundedSender<AppEvent>,
}

impl EventHandler {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let event_tx = tx.clone();

        tokio::spawn(async move {
            let mut reader = crossterm::event::EventStream::new();
            let mut tick_interval = tokio::time::interval(tick_rate);

            loop {
                let tick_delay = tick_interval.tick();
                let crossterm_event = reader.next();

                tokio::select! {
                    _ = tick_delay => {
                        if event_tx.send(AppEvent::Tick).is_err() {
                            break;
                        }
                    }
                    maybe_event = crossterm_event => {
                        match maybe_event {
                            Some(Ok(CrosstermEvent::Key(key))) => {
                                if event_tx.send(AppEvent::Input(key)).is_err() {
                                    break;
                                }
                            }
                            Some(Ok(_)) => {}
                            Some(Err(_)) => {}
                            None => break,
                        }
                    }
                }
            }
        });

        Self { rx, tx }
    }

    pub fn sender(&self) -> mpsc::UnboundedSender<AppEvent> {
        self.tx.clone()
    }
}
