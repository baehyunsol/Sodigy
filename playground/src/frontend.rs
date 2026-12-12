use iced::{Background, Color, Element, Event, Font, Size, Subscription, Task};
use iced::alignment::{Horizontal, Vertical};
use iced::border::{Border, Radius};
use iced::keyboard::{Event as KeyboardEvent, Key, Modifiers};
use iced::time::{self, Duration};
use iced::widget::{Column, Row, Theme, Space, Stack, text};
use iced::widget::button::{Button, Status as ButtonStatus, Style as ButtonStyle};
use iced::widget::checkbox::{Status as CheckboxStatus, Style as CheckboxStyle};
use iced::widget::container::{Container, Style as ContainerStyle};
use iced::widget::text_editor::{Status as TextEditorStatus, Style as TextEditorStyle};
use iced::widget::tooltip::{Position, Tooltip};
use iced::window::Event as WindowEvent;
use std::sync::atomic::{AtomicBool, Ordering};

mod input;
mod output;
mod tab;

use tab::{SPTab, TabMessage, render_tabs};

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
    bar_position: i8,
    zoom: f32,
    window_size: Size,
    notifications: Vec<(String, usize, Color)>,
}

impl Context {
    pub fn move_bar(&mut self, d: i8) -> Task<Message> {
        self.bar_position += d;

        if self.bar_position == 0 {
            self.bar_position = 1;
            Task::done(Message::Notify(String::from("That's far too left!")))
        } else if self.bar_position == 6 {
            self.bar_position = 5;
            Task::done(Message::Notify(String::from("That's far too right!")))
        } else {
            Task::none()
        }
    }

    pub fn get_section_widths(&self) -> (f32, f32) {
        (
            self.window_size.width * self.bar_position as f32 / 6.0,
            self.window_size.width * (6 - self.bar_position) as f32 / 6.0,
        )
    }

    pub fn notify(&mut self, message: String, color: Color) {
        self.notifications.push((message, 60, color));

        if self.notifications.len() > 3 {
            self.notifications = self.notifications[1..].to_vec();
        }
    }

    pub fn zoom_out(&mut self) -> Task<Message> {
        if self.zoom > 0.1 {
            self.zoom -= 0.1;
            self.input_context.zoom = self.zoom;
            self.output_context.zoom = self.zoom;
            Task::none()
        } else {
            Task::done(Message::Notify(String::from("Cannot zoom out anymore!")))
        }
    }

    pub fn zoom_in(&mut self) -> Task<Message> {
        if self.zoom < 3.0 {
            self.zoom *= 1.1;
            self.input_context.zoom = self.zoom;
            self.output_context.zoom = self.zoom;
            Task::none()
        } else {
            Task::done(Message::Notify(String::from("Cannot zoom in anymore!")))
        }
    }
}

#[derive(Clone)]
enum Message {
    Tick,
    KeyPressed { key: Key, modifiers: Modifiers },
    WindowResized(Size),
    MoveBar(i8),
    InputMessage(input::Message),
    OutputMessage(output::Message),
    Notify(String),
    None,
}

fn boot(config: &Config) -> Context {
    let window_size = Size::new(0.0, 0.0);

    Context {
        input_context: input::boot(config.length_limit, &config.session_dir, window_size),
        output_context: output::boot(&config.session_dir, window_size),
        bar_position: 4,
        zoom: 1.0,
        window_size,
        notifications: vec![],
    }
}

fn update(context: &mut Context, message: Message) -> Task<Message> {
    match message {
        Message::Tick => {
            for (_, span, _) in context.notifications.iter_mut() {
                *span -= 1;
            }

            context.notifications = context.notifications.iter().filter(
                |(_, span, _)| *span > 0
            ).map(
                |notification| notification.clone()
            ).collect();
            Task::batch(vec![
                input::update(&mut context.input_context, input::Message::Tick).map(Message::InputMessage),
                output::update(&mut context.output_context, output::Message::Tick).map(Message::OutputMessage),
            ])
        },
        Message::KeyPressed { key, modifiers } => match (key.as_ref(), modifiers.control(), modifiers.alt(), modifiers.shift()) {
            (Key::Character("-"), true, false, false) => context.zoom_out(),
            (Key::Character("="), true, false, false) => context.zoom_in(),
            _ => Task::batch(vec![
                input::update(&mut context.input_context, input::Message::KeyPressed { key: key.clone(), modifiers }).map(Message::InputMessage),
                output::update(&mut context.output_context, output::Message::KeyPressed { key, modifiers }).map(Message::OutputMessage),
            ]),
        },
        Message::WindowResized(size) => {
            context.input_context.window_size = size;
            context.output_context.window_size = size;
            context.window_size = size;
            Task::none()
        },
        Message::MoveBar(d) => context.move_bar(d),
        Message::InputMessage(input::Message::UpdatedSession(id)) => {
            context.output_context.session_id = Some(id);
            Task::none()
        },
        Message::InputMessage(input::Message::Notify(e)) => {
            context.notify(e, white());
            Task::none()
        },
        Message::InputMessage(input::Message::Error(e)) => {
            context.notify(e, red());
            Task::none()
        },
        Message::InputMessage(msg) => input::update(&mut context.input_context, msg).map(Message::InputMessage),
        Message::OutputMessage(msg) => output::update(&mut context.output_context, msg).map(Message::OutputMessage),
        Message::Notify(msg) => {
            context.notify(msg, white());
            Task::none()
        },
        Message::None => Task::none(),
    }
}

fn view<'a>(context: &'a Context) -> Element<'a, Message> {
    let (w1, w2) = context.get_section_widths();
    let sections = Row::from_vec(vec![
        Container::new(
            input::view(&context.input_context).map(Message::InputMessage)
        )
            .width(w1)
            .into(),
        Container::new(
            Column::from_vec(vec![
                Space::new().height(60.0 * context.zoom).into(),
                button("<-", Message::MoveBar(-1), blue(), context.zoom).into(),
                Space::new().height(60.0 * context.zoom).into(),
                button("->", Message::MoveBar(1), blue(), context.zoom).into(),
            ])
                .spacing(6.0 * context.zoom)
                .align_x(Horizontal::Center)
                .width(context.window_size.width * 0.06)
        )
            .width(context.window_size.width * 0.06)
            .into(),
        Container::new(
            output::view(&context.output_context).map(Message::OutputMessage)
        )
            .width(w2)
            .into(),
    ])
        .padding(4.0 * context.zoom);

    Stack::from_vec(vec![
        Container::new(sections)
            .style(|_| set_bg(black()))
            .into(),
        render_notifications(context),
    ]).into()
}

fn render_notifications<'a>(context: &'a Context) -> Element<'a, Message> {
    if context.notifications.is_empty() {
        Space::new().into()
    } else {
        assert!(context.notifications.len() <= 3);

        Container::new(
            Row::from_vec(vec![
                Column::from_vec(context.notifications.iter().map(
                    |(note, life, color)| {
                        let alpha = match life {
                            30.. => 1.0,
                            ..30 => *life as f32 / 30.0,
                        };

                        Container::new(text!("{note}").color(*color).size(14.0 * context.zoom))
                            .center_x(360.0 * context.zoom)
                            .center_y(90.0 * context.zoom)
                            .padding(8.0 * context.zoom)
                            .style(
                                move |_| {
                                    ContainerStyle {
                                        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, alpha))),
                                        border: Border {
                                            color: Color::from_rgba(1.0, 1.0, 1.0, alpha),
                                            width: 4.0,
                                            radius: Radius::new(8.0),
                                        },
                                        ..ContainerStyle::default()
                                    }
                                }
                            )
                            .into()
                    }
                ).collect())
                    .width(context.window_size.width)
                    .align_x(Horizontal::Center)
                    .spacing(16.0 * context.zoom)
                    .into()
            ])
                .width(context.window_size.width)
                .height(context.window_size.height)
                .align_y(Vertical::Bottom)
        )
            .padding(context.window_size.height * 0.1)
            .width(context.window_size.width)
            .height(context.window_size.height)
            .into()
    }
}

fn button_with_tooltip<'n, 't, 'm, Message: 'm + Clone>(name: &'n str, tooltip: &'t str, message: Message, bg_color: Color, zoom: f32) -> Tooltip<'m, Message> {
    Tooltip::new(
        button(name, message, bg_color, zoom),
        Container::new(text!("{tooltip}").size(zoom * 14.0).color(white())),
        Position::FollowCursor,
    )
        .delay(Duration::from_millis(500))
        .snap_within_viewport(true)
        .padding(zoom * 8.0)
        .gap(zoom * 40.0)
        .style(
            move |_| ContainerStyle {
                text_color: None,
                background: Some(Background::Color(gray(0.3))),
                border: Border {
                    color: white(),
                    width: zoom * 4.0,
                    radius: Radius::new(zoom * 8.0),
                },
                shadow: Default::default(),
                snap: true,
            }
        )
}

fn button<'m, Message>(name: &str, message: Message, bg_color: Color, zoom: f32) -> Button<'m, Message> {
    disabled_button(name, bg_color, zoom).on_press(message)
}

fn disabled_button<'m, Message>(name: &str, bg_color: Color, zoom: f32) -> Button<'m, Message> {
    Button::new(text!("{name}").size(zoom * 14.0))
        .style(move |_, status| {
            let (r, g, b) = (bg_color.r, bg_color.g, bg_color.b);
            let bg_color = match status {
                ButtonStatus::Hovered => Color::from_rgba(r, g, b, 0.5),
                _ => bg_color,
            };
            let invert_color = INVERT_COLOR.load(Ordering::Relaxed);
            let text_color = if ((r > 0.5 && g > 0.5 && b > 0.5) || g > 0.7 || r + g + b > 2.0) ^ invert_color {
                black()
            } else {
                white()
            };

            ButtonStyle {
                background: Some(Background::Color(bg_color)),
                text_color,
                border: Border {
                    color: black(),
                    width: 0.0,
                    radius: Radius::new(zoom * 6.0),
                },
                ..ButtonStyle::default()
            }
        })
        .padding(zoom * 8.0)
}

fn checkbox_style(_: &Theme, status: CheckboxStatus) -> CheckboxStyle {
    match status {
        CheckboxStatus::Active { .. } => CheckboxStyle {
            background: Background::Color(purple()),
            icon_color: white(),
            border: Border {
                color: white(),
                width: 0.0,
                radius: Radius::new(4.0),
            },
            text_color: Some(white()),
        },
        CheckboxStatus::Hovered { .. } => CheckboxStyle {
            background: Background::Color(purple_transparent()),
            icon_color: white_transparent(),
            border: Border {
                color: white(),
                width: 0.0,
                radius: Radius::new(4.0),
            },
            text_color: Some(white_transparent()),
        },
        CheckboxStatus::Disabled { .. } => CheckboxStyle {
            background: Background::Color(gray_transparent()),
            icon_color: white(),
            border: Border {
                color: white(),
                width: 0.0,
                radius: Radius::new(6.0),
            },
            text_color: Some(white()),
        },
    }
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

fn set_round_bg(color: Color, zoom: f32) -> ContainerStyle {
    ContainerStyle {
        background: Some(Background::Color(color)),
        border: Border {
            color: white(),
            width: 0.0,
            radius: Radius::new(zoom * 8.0),
        },
        ..Default::default()
    }
}

fn set_bg(color: Color) -> ContainerStyle {
    ContainerStyle {
        background: Some(Background::Color(color)),
        ..Default::default()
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

