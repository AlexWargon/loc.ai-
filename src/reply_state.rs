#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplyState {
    #[default]
    Idle,
    Processing,
    Generating,
    Stopping,
    Completed,
    Stopped,
    Failed,
    Working,
    Approval,
}
impl ReplyState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Processing => "Processing request",
            Self::Generating => "Generating response",
            Self::Stopping => "Stopping response…",
            Self::Completed => "Response completed",
            Self::Stopped => "Stopped",
            Self::Failed => "Response failed",
            Self::Working => "Working on the project",
            Self::Approval => "Waiting for approval",
        }
    }
    pub fn received_text(&mut self) {
        if *self == Self::Processing {
            *self = Self::Generating;
        }
    }
}
