use iced::{Element, Task};

pub struct Context {
    length_limit: usize,
}

pub enum Message {}

pub fn boot(length_limit: usize) -> Context {
    Context { length_limit }
}

pub fn update(context: &mut Context, message: &Message) -> Task<Message> {
    todo!()
}

pub fn view<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

