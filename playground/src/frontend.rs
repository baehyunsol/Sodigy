use iced::{Background, Color, Element, Event, Font, Size, Subscription, Task};
use iced::border::{Border, Radius};
use iced::keyboard::{Event as KeyboardEvent, Key, Modifiers};
use iced::time::{self, Duration};
use iced::widget::Row;
use iced::widget::text_editor::{Status as TextEditorStatus, Style as TextEditorStyle};
use iced::window::Event as WindowEvent;
use std::sync::atomic::{AtomicBool, Ordering};

mod input;
mod output;

pub struct Config {
    pub session_dir: String,
    pub length_limit: usize,
}

const DEFAULT_MONO_FONT: Font = Font::with_name("Space Mono");

pub fn run(config: Config) {
    iced::application(move || boot(&config), update, view)
        .font(include_bytes!("../resources/SpaceMono-Bold.ttf"))
        .font(include_bytes!("../resources/SpaceMono-BoldItalic.ttf"))
        .font(include_bytes!("../resources/SpaceMono-Italic.ttf"))
        .font(include_bytes!("../resources/SpaceMono-Regular.ttf"))
        .default_font(DEFAULT_MONO_FONT)
        .subscription(|_| Subscription::batch([
            time::every(Duration::from_millis(100)).map(|_| Message::Tick),
            iced::event::listen().map(|event| match event {
                Event::Keyboard(KeyboardEvent::KeyPressed { key, modifiers, .. }) => Message::KeyPressed { key, modifiers },
                Event::Window(WindowEvent::Opened { size, .. } | WindowEvent::Resized(size)) => Message::WindowResized(size),
                _ => Message::None,
            }),
        ]))
        .run().unwrap();
}

struct Context {
    input_context: input::Context,
    output_context: output::Context,
}

enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
    WindowResized(Size),
    InputMessage(input::Message),
    OutputMessage(output::Message),
    None,
}

fn boot(config: &Config) -> Context {
    Context {
        input_context: input::boot(config.length_limit),
        output_context: output::boot(&config.session_dir),
    }
}

fn update(context: &mut Context, message: Message) -> Task<Message> {
    match message {
        Message::Tick => Task::batch(vec![
            input::update(&mut context.input_context, input::Message::Tick).map(Message::InputMessage),
            output::update(&mut context.output_context, output::Message::Tick).map(Message::OutputMessage),
        ]),
        Message::KeyPressed { key, modifiers } => Task::batch(vec![
            input::update(&mut context.input_context, input::Message::KeyPressed { key, modifiers }).map(Message::InputMessage),
            output::update(&mut context.output_context, output::Message::KeyPressed { key, modifiers }).map(Message::OutputMessage),
        ]),
        Message::WindowResized(size) => {
            context.input_context.window_size = size;
            context.output_context.window_size = size;
            Task::none()
        },
        Message::InputMessage(msg) => input::update(&mut context.input_context, msg).map(Message::InputMessage),
        Message::OutputMessage(msg) => output::update(&mut context.output_context, msg).map(Message::OutputMessage),
        Message::None => Task::none(),
    }
}

fn view<'a>(context: &'a Context) -> Element<'a, Message> {
    Row::from_vec(vec![
        input::view(&context.input_context).map(Message::InputMessage),
        output::view(&context.output_context).map(Message::OutputMessage),
    ]).into()
}

fn text_editor_style(status: TextEditorStatus, zoom: f32) -> TextEditorStyle {
    let (background, border_color, border_width) = match status {
        TextEditorStatus::Active => (gray(0.3), gray(0.7), zoom * 2.0),
        TextEditorStatus::Hovered => (gray(0.3), white(), zoom * 4.0),
        TextEditorStatus::Focused { .. } => (gray(0.25), purple(), zoom * 4.0),
        TextEditorStatus::Disabled => (black(), black(), 0.0),
    };

    TextEditorStyle {
        background: Background::Color(background),
        border: Border {
            color: border_color,
            width: border_width,
            radius: Radius::new(0.0),
        },
        placeholder: gray(0.6),
        value: white(),
        selection: purple(),
    }
}

static INVERT_COLOR: AtomicBool = AtomicBool::new(false);

fn invert_color(c: Color) -> Color {
    if INVERT_COLOR.load(Ordering::Relaxed) {
        c.inverse()
    } else {
        c
    }
}

fn white() -> Color {
    invert_color(Color::from_rgb(1.0, 1.0, 1.0))
}

fn white_transparent() -> Color {
    invert_color(Color::from_rgba(1.0, 1.0, 1.0, 0.5))
}

fn black() -> Color {
    invert_color(Color::from_rgb(0.0, 0.0, 0.0))
}

fn gray(c: f32) -> Color {
    invert_color(Color::from_rgb(c, c, c))
}

fn gray_transparent() -> Color {
    invert_color(Color::from_rgba(0.5, 0.5, 0.5, 0.5))
}

fn red() -> Color {
    invert_color(Color::from_rgb(0.8, 0.2, 0.2))
}

fn red_transparent() -> Color {
    invert_color(Color::from_rgba(0.8, 0.2, 0.2, 0.5))
}

fn green() -> Color {
    invert_color(Color::from_rgb(0.2, 0.8, 0.2))
}

fn green_transparent() -> Color {
    invert_color(Color::from_rgba(0.2, 0.8, 0.2, 0.5))
}

fn blue() -> Color {
    invert_color(Color::from_rgb(0.2, 0.2, 0.8))
}

fn yellow() -> Color {
    invert_color(Color::from_rgb(0.8, 0.8, 0.2))
}

fn brown() -> Color {
    invert_color(Color::from_rgb(0.5, 0.3, 0.2))
}

fn pink() -> Color {
    invert_color(Color::from_rgb(0.9, 0.6, 0.7))
}

fn purple() -> Color {
    invert_color(Color::from_rgb(0.7, 0.5, 0.8))
}

fn purple_transparent() -> Color {
    invert_color(Color::from_rgba(0.7, 0.5, 0.8, 0.5))
}

fn skyblue() -> Color {
    invert_color(Color::from_rgb(0.5, 0.7, 0.9))
}

fn gold() -> Color {
    invert_color(Color::from_rgb(0.9, 0.8, 0.1))
}

