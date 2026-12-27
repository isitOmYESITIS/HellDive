use std::fmt;

use crate::draw::{
    DrawCommand, DrawDelta, DrawPoint, DrawPrimitive, EraseTarget, MAX_PEN_DELTAS,
    MAX_STROKE_POINTS, MIN_LINE_LENGTH_PX, MIN_PEN_DELTAS, MIN_STROKE_POINTS,
};
use crate::parser::Command;

/// Minimum width and height (in pixels) allowed for `copy` screenshots.
pub const MIN_COPY_PX: f64 = 8.0;

/// Coordinate space used by a model or parser configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateSpace {
    /// Use the coordinate space declared by the model adapter; fall back to
    /// [`Self::Pixels`] when none is declared. Never guesses from values.
    Auto,
    /// Raw frame pixel coordinates.
    Pixels,
    /// Normalized 0..=1000 coordinate grid scaled to the frame dimensions.
    Norm1000,
}

/// Dimensions of the captured frame in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSize {
    pub width: f64,
    pub height: f64,
}

impl FrameSize {
    /// Validates and constructs a positive finite frame size.
    pub fn new(width: f64, height: f64) -> Result<Self, CoordError> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(CoordError::InvalidFrameSize);
        }
        Ok(Self { width, height })
    }
}

/// Errors produced during coordinate conversion or rectangle clipping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CoordError {
    InvalidFrameSize,
    InvalidCoordinate,
    DegenerateRect,
    CopyTooSmall { min_px: f64 },
}

impl fmt::Display for CoordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFrameSize => write!(f, "frame dimensions must be finite and positive"),
            Self::InvalidCoordinate => write!(f, "coordinate is invalid for the coordinate space"),
            Self::DegenerateRect => write!(f, "rectangle is empty or outside frame bounds"),
            Self::CopyTooSmall { min_px } => {
                write!(f, "copy region must be at least {min_px}x{min_px} px")
            }
        }
    }
}

impl std::error::Error for CoordError {}

/// Resolves the effective coordinate space without guessing from values.
///
/// Explicit `Pixels` or `Norm1000` in `configured` wins. When `configured` is
/// `Auto`, uses `adapter_declared` if it names `Pixels` or `Norm1000`; otherwise
/// defaults to `Pixels`.
#[must_use]
pub fn resolve_coordinate_space(
    configured: CoordinateSpace,
    adapter_declared: Option<CoordinateSpace>,
) -> CoordinateSpace {
    match configured {
        CoordinateSpace::Pixels => CoordinateSpace::Pixels,
        CoordinateSpace::Norm1000 => CoordinateSpace::Norm1000,
        CoordinateSpace::Auto => match adapter_declared {
            Some(CoordinateSpace::Norm1000) => CoordinateSpace::Norm1000,
            Some(CoordinateSpace::Pixels | CoordinateSpace::Auto) | None => CoordinateSpace::Pixels,
        },
    }
}

/// Converts a single `(x, y)` point into physical frame pixels.
pub fn to_pixel_point(
    x: f64,
    y: f64,
    configured: CoordinateSpace,
    adapter_declared: Option<CoordinateSpace>,
    frame: FrameSize,
) -> Result<(f64, f64), CoordError> {
    if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 {
        return Err(CoordError::InvalidCoordinate);
    }

    match resolve_coordinate_space(configured, adapter_declared) {
        CoordinateSpace::Norm1000 => {
            if x > 1000.0 || y > 1000.0 {
                return Err(CoordError::InvalidCoordinate);
            }
            Ok((x / 1000.0 * frame.width, y / 1000.0 * frame.height))
        }
        CoordinateSpace::Pixels | CoordinateSpace::Auto => Ok((x, y)),
    }
}

/// Clips a pixel rectangle `(x, y, w, h)` to `[0, width] x [0, height]` and
/// rejects empty or completely out-of-frame rectangles.
pub fn clip_rect_to_frame(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    frame: FrameSize,
) -> Result<(f64, f64, f64, f64), CoordError> {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0
    {
        return Err(CoordError::DegenerateRect);
    }

    let x0 = x.clamp(0.0, frame.width);
    let y0 = y.clamp(0.0, frame.height);
    let x1 = (x + w).clamp(0.0, frame.width);
    let y1 = (y + h).clamp(0.0, frame.height);
    let clipped_w = x1 - x0;
    let clipped_h = y1 - y0;

    if clipped_w <= 0.0 || clipped_h <= 0.0 {
        return Err(CoordError::DegenerateRect);
    }

    Ok((x0, y0, clipped_w, clipped_h))
}

/// Converts coordinate fields of a parsed command into frame pixels and clips
/// `inspect`/`copy` rectangles to `frame`.
///
/// Scroll deltas (`dx`, `dy`) are left untouched.
pub fn convert_command_coords(
    cmd: &Command,
    configured: CoordinateSpace,
    adapter_declared: Option<CoordinateSpace>,
    frame: FrameSize,
) -> Result<Command, CoordError> {
    let space = resolve_coordinate_space(configured, adapter_declared);

    let converted = match cmd {
        Command::Move { x, y } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            Command::Move { x: px, y: py }
        }
        Command::Click {
            x,
            y,
            button,
            count,
        } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            Command::Click {
                x: px,
                y: py,
                button: *button,
                count: *count,
            }
        }
        Command::Double { x, y } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            Command::Double { x: px, y: py }
        }
        Command::Drag { x1, y1, x2, y2 } => {
            let (px1, py1) = to_pixel_point(*x1, *y1, space, adapter_declared, frame)?;
            let (px2, py2) = to_pixel_point(*x2, *y2, space, adapter_declared, frame)?;
            Command::Drag {
                x1: px1,
                y1: py1,
                x2: px2,
                y2: py2,
            }
        }
        Command::Scroll { x, y, dx, dy } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            Command::Scroll {
                x: px,
                y: py,
                dx: *dx,
                dy: *dy,
            }
        }
        Command::Inspect { x, y, w, h } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            let (pw, ph) = scale_extent(*w, *h, space, frame)?;
            let (cx, cy, cw, ch) = clip_rect_to_frame(px, py, pw, ph, frame)?;
            Command::Inspect {
                x: cx,
                y: cy,
                w: cw,
                h: ch,
            }
        }
        Command::Copy { x, y, w, h } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            let (pw, ph) = scale_extent(*w, *h, space, frame)?;
            let (cx, cy, cw, ch) = clip_rect_to_frame(px, py, pw, ph, frame)?;
            if cw < MIN_COPY_PX || ch < MIN_COPY_PX {
                return Err(CoordError::CopyTooSmall {
                    min_px: MIN_COPY_PX,
                });
            }
            Command::Copy {
                x: cx,
                y: cy,
                w: cw,
                h: ch,
            }
        }
        Command::PointAt { x, y, label } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            Command::PointAt {
                x: px,
                y: py,
                label: label.clone(),
            }
        }
        Command::Draw(draw_cmd) => Command::Draw(convert_draw_coords(
            draw_cmd,
            space,
            adapter_declared,
            frame,
        )?),
        other => other.clone(),
    };

    Ok(converted)
}

fn scale_extent(
    w: f64,
    h: f64,
    space: CoordinateSpace,
    frame: FrameSize,
) -> Result<(f64, f64), CoordError> {
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return Err(CoordError::DegenerateRect);
    }

    match space {
        CoordinateSpace::Norm1000 => {
            if w > 1000.0 || h > 1000.0 {
                return Err(CoordError::InvalidCoordinate);
            }
            Ok((w / 1000.0 * frame.width, h / 1000.0 * frame.height))
        }
        CoordinateSpace::Pixels | CoordinateSpace::Auto => Ok((w, h)),
    }
}

fn convert_draw_coords(
    draw_cmd: &DrawCommand,
    space: CoordinateSpace,
    adapter_declared: Option<CoordinateSpace>,
    frame: FrameSize,
) -> Result<DrawCommand, CoordError> {
    let primitive = match &draw_cmd.primitive {
        DrawPrimitive::Box {
            x,
            y,
            w,
            h,
            highlight,
        } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            let (pw, ph) = scale_extent(*w, *h, space, frame)?;
            let (cx, cy, cw, ch) = clip_rect_to_frame(px, py, pw, ph, frame)?;
            DrawPrimitive::Box {
                x: cx,
                y: cy,
                w: cw,
                h: ch,
                highlight: *highlight,
            }
        }
        DrawPrimitive::Circle { cx, cy, r } => {
            let (pcx, pcy) = to_pixel_point(*cx, *cy, space, adapter_declared, frame)?;
            if pcx > frame.width || pcy > frame.height {
                return Err(CoordError::InvalidCoordinate);
            }
            if !r.is_finite() || *r <= 0.0 {
                return Err(CoordError::DegenerateRect);
            }
            let pr = match space {
                CoordinateSpace::Norm1000 => {
                    if *r > 1000.0 {
                        return Err(CoordError::InvalidCoordinate);
                    }
                    *r / 1000.0 * frame.width.min(frame.height)
                }
                CoordinateSpace::Pixels | CoordinateSpace::Auto => *r,
            };
            DrawPrimitive::Circle {
                cx: pcx,
                cy: pcy,
                r: pr,
            }
        }
        DrawPrimitive::Ellipse { cx, cy, rx, ry } => {
            let (pcx, pcy) = to_pixel_point(*cx, *cy, space, adapter_declared, frame)?;
            if pcx > frame.width || pcy > frame.height {
                return Err(CoordError::InvalidCoordinate);
            }
            let (prx, pry) = scale_extent(*rx, *ry, space, frame)?;
            DrawPrimitive::Ellipse {
                cx: pcx,
                cy: pcy,
                rx: prx,
                ry: pry,
            }
        }
        DrawPrimitive::Line { x1, y1, x2, y2 } | DrawPrimitive::Arrow { x1, y1, x2, y2 } => {
            let (px1, py1) = to_pixel_point(*x1, *y1, space, adapter_declared, frame)?;
            let (px2, py2) = to_pixel_point(*x2, *y2, space, adapter_declared, frame)?;
            if (px2 - px1).hypot(py2 - py1) < MIN_LINE_LENGTH_PX {
                return Err(CoordError::DegenerateRect);
            }
            if matches!(draw_cmd.primitive, DrawPrimitive::Arrow { .. }) {
                DrawPrimitive::Arrow {
                    x1: px1,
                    y1: py1,
                    x2: px2,
                    y2: py2,
                }
            } else {
                DrawPrimitive::Line {
                    x1: px1,
                    y1: py1,
                    x2: px2,
                    y2: py2,
                }
            }
        }
        DrawPrimitive::Stroke { points } => {
            if !(MIN_STROKE_POINTS..=MAX_STROKE_POINTS).contains(&points.len()) {
                return Err(CoordError::InvalidCoordinate);
            }
            let mut converted = Vec::with_capacity(points.len());
            for pt in points {
                let (px, py) = to_pixel_point(pt.x, pt.y, space, adapter_declared, frame)?;
                converted.push(DrawPoint { x: px, y: py });
            }
            DrawPrimitive::Stroke { points: converted }
        }
        DrawPrimitive::Step {
            number,
            x,
            y,
            label,
        } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            DrawPrimitive::Step {
                number: *number,
                x: px,
                y: py,
                label: label.clone(),
            }
        }
        DrawPrimitive::Label { x, y, text } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            DrawPrimitive::Label {
                x: px,
                y: py,
                text: text.clone(),
            }
        }
        DrawPrimitive::Card { x, y, text } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            DrawPrimitive::Card {
                x: px,
                y: py,
                text: text.clone(),
            }
        }
        DrawPrimitive::Text { x, y, text } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            DrawPrimitive::Text {
                x: px,
                y: py,
                text: text.clone(),
            }
        }
        DrawPrimitive::Pen {
            x,
            y,
            deltas,
            marker,
        } => {
            if !(MIN_PEN_DELTAS..=MAX_PEN_DELTAS).contains(&deltas.len()) {
                return Err(CoordError::InvalidCoordinate);
            }
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            let mut converted = Vec::with_capacity(deltas.len());
            for d in deltas {
                if !d.dx.is_finite() || !d.dy.is_finite() {
                    return Err(CoordError::InvalidCoordinate);
                }
                let (pdx, pdy) = match space {
                    CoordinateSpace::Norm1000 => {
                        if !(-1000.0..=1000.0).contains(&d.dx)
                            || !(-1000.0..=1000.0).contains(&d.dy)
                        {
                            return Err(CoordError::InvalidCoordinate);
                        }
                        (d.dx / 1000.0 * frame.width, d.dy / 1000.0 * frame.height)
                    }
                    CoordinateSpace::Pixels | CoordinateSpace::Auto => (d.dx, d.dy),
                };
                if !pdx.is_finite() || !pdy.is_finite() {
                    return Err(CoordError::InvalidCoordinate);
                }
                converted.push(DrawDelta { dx: pdx, dy: pdy });
            }
            DrawPrimitive::Pen {
                x: px,
                y: py,
                deltas: converted,
                marker: *marker,
            }
        }
        DrawPrimitive::Erase {
            target: EraseTarget::Rect { x, y, w, h },
        } => {
            let (px, py) = to_pixel_point(*x, *y, space, adapter_declared, frame)?;
            let (pw, ph) = scale_extent(*w, *h, space, frame)?;
            let (cx, cy, cw, ch) = clip_rect_to_frame(px, py, pw, ph, frame)?;
            DrawPrimitive::Erase {
                target: EraseTarget::Rect {
                    x: cx,
                    y: cy,
                    w: cw,
                    h: ch,
                },
            }
        }
        DrawPrimitive::Erase {
            target: EraseTarget::Id(id),
        } => DrawPrimitive::Erase {
            target: EraseTarget::Id(id.clone()),
        },
        DrawPrimitive::Clear => DrawPrimitive::Clear,
        DrawPrimitive::Answer { markdown } => DrawPrimitive::Answer {
            markdown: markdown.clone(),
        },
    };

    Ok(DrawCommand {
        primitive,
        options: draw_cmd.options.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CoordError, CoordinateSpace, FrameSize, MIN_COPY_PX, clip_rect_to_frame,
        convert_command_coords, resolve_coordinate_space, to_pixel_point,
    };
    use crate::parser::Command;

    #[test]
    fn auto_never_guesses_from_coordinate_values() {
        let frame = FrameSize::new(1920.0, 1080.0).expect("valid frame");

        // No declared space -> Pixels, even when values are <= 1000.
        assert_eq!(
            resolve_coordinate_space(CoordinateSpace::Auto, None),
            CoordinateSpace::Pixels
        );
        assert_eq!(
            to_pixel_point(500.0, 500.0, CoordinateSpace::Auto, None, frame),
            Ok((500.0, 500.0))
        );

        // Adapter declares Norm1000 -> scales to pixels.
        assert_eq!(
            to_pixel_point(
                500.0,
                500.0,
                CoordinateSpace::Auto,
                Some(CoordinateSpace::Norm1000),
                frame
            ),
            Ok((960.0, 540.0))
        );

        // Explicit Pixels overrides adapter declaration.
        assert_eq!(
            to_pixel_point(
                500.0,
                500.0,
                CoordinateSpace::Pixels,
                Some(CoordinateSpace::Norm1000),
                frame
            ),
            Ok((500.0, 500.0))
        );
    }

    #[test]
    fn norm1000_rejects_out_of_range_values() {
        let frame = FrameSize::new(1000.0, 500.0).expect("valid frame");
        assert_eq!(
            to_pixel_point(1001.0, 100.0, CoordinateSpace::Norm1000, None, frame),
            Err(CoordError::InvalidCoordinate)
        );
        assert_eq!(
            to_pixel_point(-1.0, 100.0, CoordinateSpace::Norm1000, None, frame),
            Err(CoordError::InvalidCoordinate)
        );
    }

    #[test]
    fn clips_rects_and_enforces_min_copy_px() {
        let frame = FrameSize::new(1280.0, 720.0).expect("valid frame");
        assert_eq!(
            clip_rect_to_frame(1200.0, 700.0, 200.0, 100.0, frame),
            Ok((1200.0, 700.0, 80.0, 20.0))
        );
        assert_eq!(
            clip_rect_to_frame(1300.0, 100.0, 50.0, 50.0, frame),
            Err(CoordError::DegenerateRect)
        );

        let too_small_after_clip = Command::Copy {
            x: 1275.0,
            y: 100.0,
            w: 50.0,
            h: 50.0,
        };
        assert_eq!(
            convert_command_coords(&too_small_after_clip, CoordinateSpace::Pixels, None, frame),
            Err(CoordError::CopyTooSmall {
                min_px: MIN_COPY_PX,
            })
        );

        let norm_inspect = Command::Inspect {
            x: 500.0,
            y: 250.0,
            w: 100.0,
            h: 100.0,
        };
        assert_eq!(
            convert_command_coords(
                &norm_inspect,
                CoordinateSpace::Auto,
                Some(CoordinateSpace::Norm1000),
                frame
            ),
            Ok(Command::Inspect {
                x: 640.0,
                y: 180.0,
                w: 128.0,
                h: 72.0,
            })
        );
    }

    #[test]
    fn scroll_converts_position_but_keeps_deltas() {
        let frame = FrameSize::new(1000.0, 2000.0).expect("valid frame");
        let cmd = Command::Scroll {
            x: 500.0,
            y: 500.0,
            dx: 0.0,
            dy: -120.0,
        };
        assert_eq!(
            convert_command_coords(&cmd, CoordinateSpace::Norm1000, None, frame),
            Ok(Command::Scroll {
                x: 500.0,
                y: 1000.0,
                dx: 0.0,
                dy: -120.0,
            })
        );
    }
}
