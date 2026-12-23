// SPDX-License-Identifier: GPL-3.0-only

//! A frame on the picture of a screen, to choose a part of it with a finger or the mouse.
//!
//! Drag inside of the frame to move it, a corner or an edge to resize it, and anywhere else to
//! draw a new one. The widget keeps the frame while it is dragged and reports it when the finger
//! is lifted, so that nothing but a redraw happens for a movement.

use cosmic::iced::core::layout::{Limits, Node};
use cosmic::iced::core::renderer::{Quad, Style};
use cosmic::iced::core::widget::{Tree, tree};
use cosmic::iced::core::{
    Clipboard, Color, Event, Layout, Length, Point, Rectangle, Renderer as _, Shell, Size, image,
    mouse, touch,
};
use cosmic::widget::Widget;

use crate::screenshot::{Rect, ScreenshotImage};

/// Space around the picture. A finger can grab the frame from there, and it stays away from the
/// edges of the screen, which belong to the gestures of the system.
pub const MARGIN: f32 = 32.0;
/// How far from an edge of the frame a finger still grabs it.
const REACH: f32 = 28.0;
/// The movement that tells a drag from a touch by accident.
const SLOP: f32 = 6.0;
/// The smallest frame, in pixels of the screen.
pub const MIN_SIZE: f32 = 40.0;

const HANDLE_LENGTH: f32 = 28.0;
const HANDLE_WIDTH: f32 = 5.0;

/// The part of the frame that is dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grab {
    /// Draw a new frame
    New,
    Move,
    /// The sides that follow the finger: -1 for left or top, 1 for right or bottom, 0 for none
    Resize(i8, i8),
}

/// The place of a picture with this size, as large as it fits with the margin around it.
pub fn picture(available: Size, picture: Size) -> Rectangle {
    let scale = ((available.width - 2.0 * MARGIN) / picture.width)
        .min((available.height - 2.0 * MARGIN) / picture.height)
        .max(0.01);
    let size = Size::new(picture.width * scale, picture.height * scale);
    Rectangle::new(
        Point::new(
            (available.width - size.width) / 2.0,
            (available.height - size.height) / 2.0,
        ),
        size,
    )
}

/// What a finger at this point takes hold of.
fn grab(frame: Option<Rectangle>, point: Point, reach: f32) -> Grab {
    let Some(frame) = frame else {
        return Grab::New;
    };
    let side = |at: f32, start: f32, length: f32| {
        // A small frame keeps a middle to move it
        let inside = reach.min(length / 3.0);
        if at < start - reach || at > start + length + reach {
            None
        } else if at < start + inside {
            Some(-1)
        } else if at > start + length - inside {
            Some(1)
        } else {
            Some(0)
        }
    };
    match (
        side(point.x, frame.x, frame.width),
        side(point.y, frame.y, frame.height),
    ) {
        (Some(0), Some(0)) => Grab::Move,
        (Some(x), Some(y)) => Grab::Resize(x, y),
        _ => Grab::New,
    }
}

/// One dimension of the dragged frame: its start and its length.
fn drag_side(side: i8, start: f32, length: f32, by: f32, limit: f32) -> (f32, f32) {
    let min = MIN_SIZE.min(limit);
    let end = start + length;
    match side {
        -1 => {
            let start = (start + by).min(end - min).max(0.0);
            (start, end - start)
        }
        1 => (start, (end + by).max(start + min).min(limit) - start),
        _ => (start, length),
    }
}

/// The frame after a finger that took hold of it moved.
fn dragged(
    grab: Grab,
    frame: Option<Rectangle>,
    from: Point,
    to: Point,
    screen: Size,
) -> Rectangle {
    let new = |from: f32, to: f32, limit: f32| {
        let (from, to) = (from.clamp(0.0, limit), to.clamp(0.0, limit));
        let length = (to - from).abs().max(MIN_SIZE.min(limit));
        // It grows away from where the finger was put down
        let start = if to < from { from - length } else { from };
        (start.min(limit - length).max(0.0), length)
    };
    let by = to - from;
    let ((x, width), (y, height)) = match (grab, frame) {
        (Grab::New, _) | (_, None) => (
            new(from.x, to.x, screen.width),
            new(from.y, to.y, screen.height),
        ),
        (Grab::Move, Some(frame)) => (
            (
                (frame.x + by.x).min(screen.width - frame.width).max(0.0),
                frame.width,
            ),
            (
                (frame.y + by.y).min(screen.height - frame.height).max(0.0),
                frame.height,
            ),
        ),
        (Grab::Resize(x, y), Some(frame)) => (
            drag_side(x, frame.x, frame.width, by.x, screen.width),
            drag_side(y, frame.y, frame.height, by.y, screen.height),
        ),
    };
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    /// `None` for the mouse
    finger: Option<touch::Finger>,
    grab: Grab,
    from: Point,
    /// The finger moved far enough for a drag
    moved: bool,
    /// The frame during the drag
    frame: Option<Rectangle>,
}

#[derive(Debug, Default)]
struct State {
    drag: Option<Drag>,
}

/// The part of the screen for a saved frame: moved and cut until it fits, for example after the
/// tablet was turned, or a new one in the middle if there is none to use.
pub fn fit(frame: Option<Rect>, screen: Rect) -> Rect {
    let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
    let min = MIN_SIZE as i32;
    match frame {
        Some(frame) if frame.right - frame.left >= min && frame.bottom - frame.top >= min => {
            let side = |start: i32, end: i32, from: i32, length: i32| {
                let size = (end - start).min(length);
                let start = start.clamp(from, from + length - size);
                (start, start + size)
            };
            let (left, right) = side(frame.left, frame.right, screen.left, width);
            let (top, bottom) = side(frame.top, frame.bottom, screen.top, height);
            Rect {
                left,
                top,
                right,
                bottom,
            }
        }
        _ => Rect {
            left: screen.left + width / 5,
            top: screen.top + height / 5,
            right: screen.right - width / 5,
            bottom: screen.bottom - height / 5,
        },
    }
}

/// What a finger does to the frame.
pub enum Edit<'a, Message> {
    /// Move, resize and draw it
    Frame(Box<dyn Fn(Rect) -> Message + 'a>),
    /// Nothing but this, when it taps the picture
    Tap(Message),
}

pub struct Region<'a, Message> {
    image: &'a ScreenshotImage,
    /// The screen that the picture shows
    screen: Rect,
    /// The chosen part, in pixels of that screen
    frame: Option<Rectangle>,
    edit: Edit<'a, Message>,
}

impl<'a, Message> Region<'a, Message> {
    /// `frame` has the coordinates of all screens together, like `screen`.
    pub fn new(
        image: &'a ScreenshotImage,
        screen: Rect,
        frame: Option<Rect>,
        edit: Edit<'a, Message>,
    ) -> Self {
        let frame = frame
            .and_then(|frame| frame.intersect(screen))
            .map(|frame| Rectangle {
                x: (frame.left - screen.left) as f32,
                y: (frame.top - screen.top) as f32,
                width: (frame.right - frame.left) as f32,
                height: (frame.bottom - frame.top) as f32,
            });
        Self {
            image,
            screen,
            frame,
            edit,
        }
    }

    fn screen_size(&self) -> Size {
        Size::new(
            (self.screen.right - self.screen.left) as f32,
            (self.screen.bottom - self.screen.top) as f32,
        )
    }

    fn scale(&self, bounds: Rectangle) -> f32 {
        picture(bounds.size(), self.screen_size()).width / self.screen_size().width
    }

    fn to_rect(&self, frame: Rectangle) -> Rect {
        let at = |from: i32, by: f32| from + by.round() as i32;
        Rect {
            left: at(self.screen.left, frame.x),
            top: at(self.screen.top, frame.y),
            right: at(self.screen.left, frame.x + frame.width),
            bottom: at(self.screen.top, frame.y + frame.height),
        }
    }

    /// A point of the window in pixels of the screen that the picture shows.
    fn to_screen(&self, bounds: Rectangle, point: Point) -> Point {
        let picture = picture(bounds.size(), self.screen_size());
        let scale = self.scale(bounds);
        Point::new(
            (point.x - bounds.x - picture.x) / scale,
            (point.y - bounds.y - picture.y) / scale,
        )
    }
}

impl<Message: Clone> Widget<Message, cosmic::Theme, cosmic::Renderer> for Region<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &cosmic::Renderer, limits: &Limits) -> Node {
        Node::new(limits.resolve(Length::Fill, Length::Fill, Size::ZERO))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &cosmic::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        enum Step {
            Down(Option<touch::Finger>, Point),
            Moved(Option<touch::Finger>, Point),
            Up(Option<touch::Finger>),
        }

        let step = match event {
            Event::Touch(event) => match *event {
                touch::Event::FingerPressed { id, position } => Step::Down(Some(id), position),
                touch::Event::FingerMoved { id, position } => Step::Moved(Some(id), position),
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. } => {
                    Step::Up(Some(id))
                }
            },
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                match cursor.position() {
                    Some(position) => Step::Down(None, position),
                    None => return,
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => Step::Moved(None, *position),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Step::Up(None),
            _ => return,
        };

        let bounds = layout.bounds();
        let scale = self.scale(bounds);
        let screen = self.screen_size();
        let editable = matches!(self.edit, Edit::Frame(_));
        let state = tree.state.downcast_mut::<State>();

        match step {
            Step::Down(finger, position) => {
                // Further fingers do nothing
                if state.drag.is_none() && bounds.contains(position) {
                    let from = self.to_screen(bounds, position);
                    state.drag = Some(Drag {
                        finger,
                        grab: grab(self.frame, from, REACH / scale),
                        from,
                        moved: false,
                        frame: None,
                    });
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            Step::Moved(finger, position) => {
                let to = self.to_screen(bounds, position);
                if let Some(drag) = &mut state.drag
                    && drag.finger == finger
                {
                    if drag.moved || drag.from.distance(to) * scale > SLOP {
                        drag.moved = true;
                        drag.frame =
                            editable.then(|| dragged(drag.grab, self.frame, drag.from, to, screen));
                        shell.request_redraw();
                    }
                    shell.capture_event();
                }
            }
            Step::Up(finger) => {
                if state.drag.is_some_and(|drag| drag.finger == finger) {
                    let drag = state.drag.take();
                    match &self.edit {
                        Edit::Frame(on_change) => {
                            if let Some(frame) = drag.and_then(|drag| drag.frame) {
                                self.frame = Some(frame);
                                shell.publish(on_change(self.to_rect(frame)));
                            }
                        }
                        Edit::Tap(on_tap) => {
                            if drag.is_some_and(|drag| !drag.moved)
                                && !matches!(event, Event::Touch(touch::Event::FingerLost { .. }))
                            {
                                shell.publish(on_tap.clone());
                            }
                        }
                    }
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &cosmic::Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let Some(position) = cursor.position_over(bounds) else {
            return mouse::Interaction::None;
        };
        if matches!(self.edit, Edit::Tap(_)) {
            return mouse::Interaction::Pointer;
        }
        let drag = tree.state.downcast_ref::<State>().drag;
        let grab = drag.map_or_else(
            || {
                grab(
                    self.frame,
                    self.to_screen(bounds, position),
                    REACH / self.scale(bounds),
                )
            },
            |drag| drag.grab,
        );
        match grab {
            Grab::New => mouse::Interaction::Crosshair,
            Grab::Move if drag.is_some() => mouse::Interaction::Grabbing,
            Grab::Move => mouse::Interaction::Grab,
            Grab::Resize(_, 0) => mouse::Interaction::ResizingHorizontally,
            Grab::Resize(0, _) => mouse::Interaction::ResizingVertically,
            Grab::Resize(x, y) if x == y => mouse::Interaction::ResizingDiagonallyDown,
            Grab::Resize(..) => mouse::Interaction::ResizingDiagonallyUp,
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut cosmic::Renderer,
        theme: &cosmic::Theme,
        _style: &Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let picture =
            picture(bounds.size(), self.screen_size()) + (bounds.position() - Point::ORIGIN);
        let scale = self.scale(bounds);
        image::Renderer::draw_image(
            renderer,
            image::Image::new(self.image.handle.clone()),
            picture,
            bounds,
        );
        let drag = tree.state.downcast_ref::<State>().drag;
        let frame = drag.and_then(|drag| drag.frame).or(self.frame);
        // Above the picture
        renderer.with_layer(bounds, |renderer| {
            self.draw_frame(renderer, theme, picture, scale, frame);
        });
    }
}

impl<Message> Region<'_, Message> {
    fn draw_frame(
        &self,
        renderer: &mut cosmic::Renderer,
        theme: &cosmic::Theme,
        picture: Rectangle,
        scale: f32,
        frame: Option<Rectangle>,
    ) {
        // Without a frame, all of the picture is left out
        let frame = frame.unwrap_or(Rectangle::new(Point::ORIGIN, Size::ZERO));
        let frame = Rectangle::new(
            Point::new(picture.x + frame.x * scale, picture.y + frame.y * scale),
            Size::new(frame.width * scale, frame.height * scale),
        );

        let mut fill = |x: f32, y: f32, width: f32, height: f32, radius: f32, color: Color| {
            if width > 0.0 && height > 0.0 {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle {
                            x,
                            y,
                            width,
                            height,
                        },
                        border: cosmic::iced::core::Border {
                            radius: radius.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    color,
                );
            }
        };

        // What is left out gets darker
        let shade = Color::from_rgba(0.0, 0.0, 0.0, 0.55);
        let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
        let end = picture.x + picture.width;
        fill(
            picture.x,
            picture.y,
            picture.width,
            frame.y - picture.y,
            0.0,
            shade,
        );
        fill(
            picture.x,
            bottom,
            picture.width,
            picture.y + picture.height - bottom,
            0.0,
            shade,
        );
        fill(
            picture.x,
            frame.y,
            frame.x - picture.x,
            frame.height,
            0.0,
            shade,
        );
        fill(right, frame.y, end - right, frame.height, 0.0, shade);

        if frame.width <= 0.0 {
            return;
        }

        // The frame lies around the chosen part and covers nothing of it
        let accent = Color::from(theme.cosmic().accent_color());
        let line = 2.0;
        fill(
            frame.x - line,
            frame.y - line,
            frame.width + 2.0 * line,
            line,
            0.0,
            accent,
        );
        fill(
            frame.x - line,
            bottom,
            frame.width + 2.0 * line,
            line,
            0.0,
            accent,
        );
        fill(frame.x - line, frame.y, line, frame.height, 0.0, accent);
        fill(right, frame.y, line, frame.height, 0.0, accent);

        if matches!(self.edit, Edit::Tap(_)) {
            return;
        }

        // Thicker where a finger takes hold of it
        let wide = HANDLE_WIDTH;
        let round = wide / 2.0;
        let long = |length: f32| HANDLE_LENGTH.min(length / 3.0) + wide;
        let (across, down) = (long(frame.width), long(frame.height));
        for x in [frame.x - wide, right + wide - across] {
            fill(x, frame.y - wide, across, wide, round, accent);
            fill(x, bottom, across, wide, round, accent);
        }
        for y in [frame.y - wide, bottom + wide - down] {
            fill(frame.x - wide, y, wide, down, round, accent);
            fill(right, y, wide, down, round, accent);
        }
        let middle = Point::new(frame.center_x(), frame.center_y());
        fill(
            middle.x - across / 2.0,
            frame.y - wide,
            across,
            wide,
            round,
            accent,
        );
        fill(middle.x - across / 2.0, bottom, across, wide, round, accent);
        fill(
            frame.x - wide,
            middle.y - down / 2.0,
            wide,
            down,
            round,
            accent,
        );
        fill(right, middle.y - down / 2.0, wide, down, round, accent);
    }
}

impl<'a, Message: Clone + 'a> From<Region<'a, Message>> for cosmic::Element<'a, Message> {
    fn from(region: Region<'a, Message>) -> Self {
        cosmic::Element::new(region)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Size = Size::new(1280.0, 800.0);

    fn frame(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_finger_grabs_the_part_that_is_near() {
        let at = |x, y| {
            grab(
                Some(frame(200.0, 200.0, 400.0, 300.0)),
                Point::new(x, y),
                28.0,
            )
        };
        assert_eq!(at(400.0, 350.0), Grab::Move);
        assert_eq!(at(180.0, 220.0), Grab::Resize(-1, -1));
        assert_eq!(at(620.0, 520.0), Grab::Resize(1, 1));
        assert_eq!(at(400.0, 180.0), Grab::Resize(0, -1));
        assert_eq!(at(590.0, 350.0), Grab::Resize(1, 0));
        assert_eq!(at(400.0, 100.0), Grab::New);
        assert_eq!(grab(None, Point::ORIGIN, 28.0), Grab::New);
    }

    #[test]
    fn a_small_frame_can_still_be_moved() {
        let small = Some(frame(200.0, 200.0, 40.0, 40.0));
        assert_eq!(grab(small, Point::new(220.0, 220.0), 28.0), Grab::Move);
    }

    #[test]
    fn the_frame_stays_on_the_screen() {
        let start = Some(frame(200.0, 200.0, 400.0, 300.0));
        let drag = |grab, x, y| dragged(grab, start, Point::ORIGIN, Point::new(x, y), SCREEN);
        assert_eq!(
            drag(Grab::Move, 5000.0, -5000.0),
            frame(880.0, 0.0, 400.0, 300.0)
        );
        assert_eq!(
            drag(Grab::Resize(1, 1), 5000.0, 5000.0),
            frame(200.0, 200.0, 1080.0, 600.0)
        );
        // It does not turn over, but stops at the smallest size
        assert_eq!(
            drag(Grab::Resize(-1, 0), 5000.0, 50.0),
            frame(560.0, 200.0, 40.0, 300.0)
        );
    }

    #[test]
    fn a_new_frame_is_drawn_in_any_direction() {
        let draw = |from, to| dragged(Grab::New, None, from, to, SCREEN);
        assert_eq!(
            draw(Point::new(500.0, 400.0), Point::new(100.0, 300.0)),
            frame(100.0, 300.0, 400.0, 100.0)
        );
        assert_eq!(
            draw(Point::new(1270.0, 790.0), Point::new(1400.0, 900.0)),
            frame(1240.0, 760.0, 40.0, 40.0)
        );
    }

    #[test]
    fn a_saved_frame_fits_after_the_tablet_was_turned() {
        let rect = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        let upright = rect(0, 0, 800, 1280);
        assert_eq!(
            fit(Some(rect(900, 100, 1200, 700)), upright),
            rect(500, 100, 800, 700)
        );
        assert_eq!(
            fit(Some(rect(0, 0, 1280, 800)), upright),
            rect(0, 0, 800, 800)
        );
        let middle = rect(160, 256, 640, 1024);
        assert_eq!(fit(None, upright), middle);
        assert_eq!(fit(Some(Rect::default()), upright), middle);
    }

    #[test]
    fn the_picture_fits_with_its_margin() {
        let place = picture(Size::new(1280.0, 700.0), SCREEN);
        assert!(place.y >= MARGIN - 0.1 && place.x >= MARGIN);
        assert!((place.width / place.height - 1.6).abs() < 0.001);
    }
}
