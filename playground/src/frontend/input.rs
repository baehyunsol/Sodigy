use super::{
    SPTab,
    TabMessage,
    brown,
    button,
    checkbox_style,
    gray,
    render_tabs,
    set_bg,
    text_editor_style,
    yellow,
};
use crate::{Error, Session, SessionId};
use iced::{Element, Size, Task};
use iced::alignment::Vertical;
use iced::keyboard::{Key, Modifiers, key::Named as NamedKey};
use iced::widget::{Checkbox, Column, Container, Row};
use iced::widget::text_editor::{
    Action as TextEditorAction,
    Binding,
    Content as TextEditorContent,
    KeyPress,
    TextEditor,
};

pub struct Context {
    length_limit: usize,
    session_dir: String,
    curr_tab: Tab,
    code_editor_content: TextEditorContent,
    optimize_flag: bool,
    curr_session: Option<SessionId>,
    pub has_popup: bool,  // parent will update this
    pub window_size: Size,
    pub zoom: f32,
    pub tick_count: usize,
}

#[derive(Clone)]
pub enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
    EditCode(TextEditorAction),
    ToggleOptimize(bool),
    OpenPopup { curr: Popup, prev: Option<Popup> },
    OpenTab(Tab),
    UpdateSession { force: bool },
    UpdatedSession(SessionId),
    Notify(String),
    Error(String),
}

impl TabMessage for Message {
    type Tab = Tab;

    fn open_tab(tab: Tab) -> Message {
        Message::OpenTab(tab)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tab {
    Input,
    Items,
}

impl SPTab for Tab {
    fn all_tabs() -> &'static [Tab] {
        &[Tab::Input, Tab::Items]
    }

    fn name(&self) -> &'static str {
        match self {
            Tab::Input => "input",
            Tab::Items => "items",
        }
    }
}

#[derive(Clone)]
pub enum Popup {
    Config,
}

pub fn boot(
    length_limit: usize,
    session_dir: &str,
    window_size: Size,
) -> Context {
    Context {
        length_limit,
        session_dir: session_dir.to_string(),
        curr_tab: Tab::Input,
        code_editor_content: TextEditorContent::new(),
        optimize_flag: false,
        curr_session: None,
        has_popup: false,
        window_size,
        zoom: 1.0,
        tick_count: 0,
    }
}

pub fn update(context: &mut Context, message: Message) -> Task<Message> {
    match try_update(context, message) {
        Ok(task) => task,
        Err(e) => Task::done(Message::Error(format!("{e:?}"))),
    }
}

fn try_update(context: &mut Context, message: Message) -> Result<Task<Message>, Error> {
    match message {
        Message::Tick => {
            context.tick_count += 1;

            if context.tick_count % 16 == 0 {
                Ok(Task::done(Message::UpdateSession { force: false }))
            } else {
                Ok(Task::none())
            }
        },
        Message::KeyPressed { key, modifiers } => match (key.as_ref(), modifiers.control(), modifiers.alt(), modifiers.shift()) {
            (Key::Named(NamedKey::Enter), true, false, false) => todo!(),
            _ => Ok(Task::none()),
        },
        Message::EditCode(action) => {
            context.code_editor_content.perform(action);
            Ok(Task::none())
        },
        Message::ToggleOptimize(flag) => {
            context.optimize_flag = flag;
            Ok(Task::none())
        },
        Message::OpenPopup { curr, prev } => todo!(),
        Message::OpenTab(tab) => {
            context.curr_tab = tab;
            Ok(Task::none())
        },
        Message::UpdateSession { force } => {
            let code = context.code_editor_content.text();

            if code.len() > context.length_limit {
                return Ok(Task::done(Message::Notify(String::from("The code is too long to run!"))));
            }

            if code.is_empty() && !force {
                return Ok(Task::none());
            }

            let session = Session::new(code, context.optimize_flag);

            if let Some(curr_session) = context.curr_session && curr_session == session.id {
                return Ok(Task::none());
            }

            session.store(&context.session_dir)?;
            context.curr_session = Some(session.id);
            Ok(Task::done(Message::UpdatedSession(session.id)))
        },
        Message::UpdatedSession(_) => unreachable!(),
        Message::Notify(_) => unreachable!(),
        Message::Error(_) => unreachable!(),
    }
}

pub fn view<'a>(context: &'a Context) -> Element<'a, Message> {
    let tab = match &context.curr_tab {
        Tab::Input => render_input_tab(context),
        Tab::Items => render_items_tab(context),
    };

    Column::from_vec(vec![
        render_tabs(context.curr_tab, context.has_popup, context.zoom, context.window_size),
        render_buttons(context),
        tab,
    ])
        .padding(8.0 * context.zoom)
        .spacing(8.0 * context.zoom)
        .into()
}

fn render_buttons<'a>(context: &'a Context) -> Element<'a, Message> {
    let buttons = vec![
        button("Config", Message::OpenPopup { curr: Popup::Config, prev: None }, brown(), context.zoom),
        button("Run", Message::UpdateSession { force: true }, yellow(), context.zoom),
    ];

    let mut buttons: Vec<Element<Message>> = if context.has_popup {
        buttons.into_iter().map(|button| button.on_press_maybe(None).into()).collect()
    } else {
        buttons.into_iter().map(|button| button.into()).collect()
    };
    buttons.push(
        Checkbox::new(context.optimize_flag)
            .label("optimize")
            .on_toggle(Message::ToggleOptimize)
            .size(14.0 * context.zoom)
            .text_size(14.0 * context.zoom)
            .style(checkbox_style)
            .into()
    );

    Container::new(
        Row::from_vec(buttons)
            .padding(8.0 * context.zoom)
            .spacing(8.0 * context.zoom)
            .width(context.window_size.width)
            .align_y(Vertical::Center)
    )
        .style(|_| set_bg(gray(0.3)))
        .into()
}

fn render_input_tab<'a>(context: &'a Context) -> Element<'a, Message> {
    TextEditor::new(&context.code_editor_content)
        .size(14.0 * context.zoom)
        .on_action(Message::EditCode)
        .key_binding(|key_press| {
            let KeyPress { key, modifiers, .. } = &key_press;

            match (key.as_ref(), modifiers.control()) {
                (Key::Named(NamedKey::Enter), true) => Some(Binding::Sequence(vec![Binding::Unfocus, Binding::Custom(Message::UpdateSession { force: true })])),
                _ => Binding::from_key_press(key_press),
            }
        })
        .height(400.0 * context.zoom)
        .style(move |_, status| text_editor_style(status, context.zoom))
        .into()
}

fn render_items_tab<'a>(context: &Context) -> Element<'a, Message> {
    todo!()
}

