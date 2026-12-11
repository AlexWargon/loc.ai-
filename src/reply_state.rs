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
            Self::Processing => "Обрабатывает запрос",
            Self::Generating => "Генерирует ответ",
            Self::Stopping => "Останавливаю ответ…",
            Self::Completed => "Ответ завершён",
            Self::Stopped => "Остановлено",
            Self::Failed => "Ошибка ответа",
            Self::Working => "Работает с проектом",
            Self::Approval => "Ожидает подтверждения",
        }
    }
    pub fn received_text(&mut self) {
        if *self == Self::Processing {
            *self = Self::Generating;
        }
    }
}
