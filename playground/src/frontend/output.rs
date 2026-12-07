use iced::{Element, Task};

pub struct Context {
    session_dir: String,
}

pub enum Message {}

pub fn boot(session_dir: &str) -> Context {
    Context {
        session_dir: session_dir.to_string(),
    }
}

pub fn update(context: &mut Context, message: Message) -> Task<Message> {
    todo!()
}

pub fn view<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

