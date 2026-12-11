use crate::markdown::MarkdownFile;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
pub enum TaskEvent {
    Log(String),
    FileUpdated {
        index: usize,
        content: String,
        note: String,
        status: crate::markdown::FileStatus,
    },
    Progress {
        current: usize,
        total: usize,
    },
    Finished,
    Failed(String),
}

/// 跨线程共享的任务状态。
#[derive(Default, Clone)]
pub struct SharedTaskState {
    pub files: Arc<Mutex<Vec<MarkdownFile>>>,
    pub cancelled: Arc<Mutex<bool>>,
    pub events: Arc<Mutex<Vec<TaskEvent>>>,
}

impl SharedTaskState {
    pub fn new(files: Vec<MarkdownFile>) -> Self {
        Self {
            files: Arc::new(Mutex::new(files)),
            cancelled: Arc::new(Mutex::new(false)),
            events: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn cancel(&self) {
        *self.cancelled.lock().await = true;
    }

    pub async fn is_cancelled(&self) -> bool {
        *self.cancelled.lock().await
    }

    pub async fn push_event(&self, event: TaskEvent) {
        self.events.lock().await.push(event);
    }

    pub async fn drain_events(&self) -> Vec<TaskEvent> {
        let mut events = self.events.lock().await;
        std::mem::take(&mut *events)
    }
}
