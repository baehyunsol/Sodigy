use super::{red, white};
use crate::{Error, Session, SessionId};
use iced::{Element, Size, Task};
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Column, Row, text};

pub struct Context {
    session_dir: String,

    // If the id and session are different, it'll update the session.
    // The id is updated by the parent.
    pub session_id: Option<SessionId>,
    session: Option<Session>,

    curr_tab: Tab,
    tick_count: usize,
    pub window_size: Size,
    pub zoom: f32,
}

impl Context {
    pub fn has_popup(&self) -> bool {
        false
    }
}

pub enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
}

enum Tab {
    Compile,
    Run,
    Bytecode,
    Rust,
}

pub fn boot(session_dir: &str, window_size: Size) -> Context {
    Context {
        session_dir: session_dir.to_string(),
        session_id: None,
        session: None,
        curr_tab: Tab::Compile,
        tick_count: 0,
        window_size,
        zoom: 1.0,
    }
}

pub fn update(context: &mut Context, message: Message) -> Task<Message> {
    match try_update(context, message) {
        Ok(task) => task,
        Err(e) => todo!(),
    }
}

fn try_update(context: &mut Context, message: Message) -> Result<Task<Message>, Error> {
    match message {
        Message::Tick => {
            context.tick_count += 1;

            // The session view is updated every 0.8 seconds.
            if context.tick_count % 8 == 0 && let Some(session_id) = context.session_id {
                if let Some(session) = &context.session && session.complete {
                    // It's already complete!
                } else {
                    context.session = Some(session_id.load(&context.session_dir)?);
                }
            }
        },
        Message::KeyPressed { key, modifiers } => match (key.as_ref(), modifiers.control(), modifiers.alt(), modifiers.shift()) {
            (Key::Character("3"), false, true, true) => {
                if !context.has_popup() {
                    context.curr_tab = Tab::Compile;
                }
            },
            _ => {},
        },
    }

    Ok(Task::none())
}

pub fn view<'a>(context: &Context) -> Element<'a, Message> {
    let tab = match (&context.curr_tab, &context.session) {
        (_, Some(Session { error: Some(error), .. })) => text!("<error>: {error}").size(14.0 * context.zoom).color(red()).into(),
        (Tab::Compile, _) => render_compile_tab(context),
        (Tab::Run, _) => render_run_tab(context),
        (Tab::Bytecode, _) => render_bytecode_tab(context),
        (Tab::Rust, _) => render_rust_tab(context),
    };

    Column::from_vec(vec![
        render_tabs(context),
        tab,
    ]).into()
}

fn render_tabs<'a>(context: &Context) -> Element<'a, Message> {
    Row::from_vec(vec![]).into()  // TODO
}

fn render_compile_tab<'a>(context: &Context) -> Element<'a, Message> {
    match &context.session {
        Some(Session { compile_timeout: Some(true), .. }) => todo!(),
        Some(Session { compile_pass: Some(pass), compile_result: Some(result), .. }) => todo!(),
        _ => text!("waiting...").size(context.zoom * 14.0).color(white()).into(),
    }
}

fn render_run_tab<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

fn render_bytecode_tab<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

fn render_rust_tab<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

