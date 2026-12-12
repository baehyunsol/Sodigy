use super::{
    SPTab,
    TabMessage,
    black,
    gray,
    red,
    render_tabs,
    set_bg,
    white,
};
use crate::{Error, Session, SessionId};
use iced::{Element, Size, Task};
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Column, Container, Scrollable, text};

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

#[derive(Clone)]
pub enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
    OpenTab(Tab),
}

impl TabMessage for Message {
    type Tab = Tab;

    fn open_tab(tab: Tab) -> Self {
        Message::OpenTab(tab)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Tab {
    Compile,
    Run,
    Bytecode,
    Rust,
}

impl SPTab for Tab {
    fn all_tabs() -> &'static [Tab] {
        &[Tab::Compile, Tab::Run, Tab::Bytecode, Tab::Rust]
    }

    fn name(&self) -> &'static str {
        match self {
            Tab::Compile => "compile",
            Tab::Run => "run",
            Tab::Bytecode => "bytecode",
            Tab::Rust => "rust",
        }
    }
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
                if let Some(session) = &context.session && session.complete && session.id == session_id {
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
        Message::OpenTab(tab) => {
            context.curr_tab = tab;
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
        render_tabs(context.curr_tab, context.has_popup(), context.zoom, context.window_size),
        Container::new(tab)
            .padding(8.0 * context.zoom)
            .width(context.window_size.width)
            .height(400.0 * context.zoom)
            .style(|_| set_bg(gray(0.3)))
            .into(),
    ])
        .padding(8.0 * context.zoom)
        .spacing(8.0 * context.zoom)
        .into()
}

fn render_compile_tab<'a>(context: &Context) -> Element<'a, Message> {
    match &context.session {
        Some(Session { compile_timeout: Some(true), .. }) => text!("<error>: compile timeout").size(14.0 * context.zoom).color(red()).into(),
        Some(Session { compile_pass: Some(pass), compile_result: Some(result), .. }) => Column::from_vec(vec![
            text!("--- exit code ---").size(14.0 * context.zoom).color(white()).into(),
            text!("{}", result.status.unwrap_or(-1)).size(14.0 * context.zoom).color(white()).into(),
            text!("--- elapsed ms ---").size(14.0 * context.zoom).color(white()).into(),
            text!("{}", result.elapsed_ms).size(14.0 * context.zoom).color(white()).into(),
            text!("--- stdout ---").size(14.0 * context.zoom).color(white()).into(),
            Scrollable::new(
                Container::new(
                    text!("{}", result.stdout)
                        .size(14.0 * context.zoom)
                        .color(white())
                )
                    .padding(4.0 * context.zoom)
                    .style(|_| set_bg(black()))
            )
                .horizontal()
                .into(),
            text!("--- stderr ---").size(14.0 * context.zoom).color(white()).into(),
            Scrollable::new(
                Container::new(
                    text!("{}", result.stderr)
                        .size(14.0 * context.zoom)
                        .color(white())
                )
                    .padding(4.0 * context.zoom)
                    .style(|_| set_bg(black()))
            )
                .horizontal()
                .into(),
        ]).into(),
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

