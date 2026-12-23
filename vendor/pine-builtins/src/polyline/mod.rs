//! The `polyline.*` namespace: a multi-point line built from an array of
//! `chart.point`s. Id-based over the shared [`DrawingOutput`] sink.

use pine_builtin_macro::BuiltinFunction;
use pine_core::{Color, DrawingOutput, Extend, LineObject, LineOutput, LineStyle, PineOutput, PolylineObject, XLoc};
use pine_interpreter::{Interpreter, RuntimeError, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// polyline.new(points, curved, closed, xloc, line_color, fill_color,
/// line_style, line_width) - A polyline through an array of `chart.point`s.
#[derive(BuiltinFunction)]
#[builtin(name = "polyline.new")]
struct PolylineNew<O: PineOutput + DrawingOutput + LineOutput> {
    points: Value<O>,
    #[arg(default = false)]
    curved: bool,
    #[arg(default = false)]
    closed: bool,
    #[arg(default = "bar_index")]
    xloc: String,
    #[arg(default = None)]
    line_color: Option<Color>,
    #[arg(default = None)]
    fill_color: Option<Color>,
    #[arg(default = "solid")]
    line_style: String,
    #[arg(default = 1.0)]
    line_width: f64,
}

impl<O: PineOutput + DrawingOutput + LineOutput> PolylineNew<O> {
    fn execute(&self, ctx: &mut Interpreter<O>) -> Result<Value<O>, RuntimeError> {
        let Value::Array(points) = &self.points else {
            return Err(RuntimeError::TypeError(
                "polyline.new: expected an array of points".into(),
            ));
        };
        let points: Vec<(f64, f64)> = points
            .borrow()
            .iter()
            .map(crate::chart::point_coords)
            .collect::<Result<_, _>>()?;
        // Changed for OpenView: a polyline is also recorded as its line segments, so a
        // host that draws lines shows it (straight segments, no inner fill).
        let mut ends: Vec<_> = points.windows(2).map(|w| (w[0], w[1])).collect();
        if self.closed && points.len() > 2 {
            ends.push((points[points.len() - 1], points[0]));
        }
        let xloc = if self.xloc.contains("time") { XLoc::BarTime } else { XLoc::BarIndex };
        let lines: Vec<usize> = ends
            .into_iter()
            .map(|(a, b)| {
                ctx.output.add_line(LineObject {
                    x1: a.0, y1: a.1, x2: b.0, y2: b.1,
                    xloc: xloc.clone(), extend: Extend::None, color: self.line_color.clone(),
                    style: LineStyle::StyleSolid, width: self.line_width,
                })
            })
            .collect();
        let id = ctx.output.add_polyline(PolylineObject {
            points,
            curved: self.curved,
            closed: self.closed,
            xloc: self.xloc.clone(),
            line_color: self.line_color.clone(),
            fill_color: self.fill_color.clone(),
            line_style: self.line_style.clone(),
            line_width: self.line_width,
        });
        SEGMENTS.with(|s| s.borrow_mut().insert(id, lines));
        Ok(Value::Number(id as f64))
    }
}

thread_local! {
    /// Line ids behind each polyline, for `polyline.delete`.
    static SEGMENTS: RefCell<HashMap<usize, Vec<usize>>> = RefCell::default();
}

/// polyline.delete(id) - Remove the polyline.
#[derive(BuiltinFunction)]
#[builtin(name = "polyline.delete")]
struct PolylineDelete<O: PineOutput + DrawingOutput + LineOutput> {
    id: Value<O>,
}

impl<O: PineOutput + DrawingOutput + LineOutput> PolylineDelete<O> {
    fn execute(
        &self,
        ctx: &mut Interpreter<O>,
    ) -> Result<Value<O>, RuntimeError> {
        let id = self.id.as_number()? as usize;
        ctx.output.delete_polyline(id);
        for line in SEGMENTS.with(|s| s.borrow_mut().remove(&id)).unwrap_or_default() {
            ctx.output.delete_line(line);
        }
        Ok(Value::Na)
    }
}

/// Register the `polyline.*` namespace object.
pub fn register<O: PineOutput + DrawingOutput + LineOutput>() -> Value<O> {
    let mut members: HashMap<String, Value<O>> = HashMap::new();
    members.insert("new".to_string(), PolylineNew::<O>::builtin_value());
    members.insert("delete".to_string(), PolylineDelete::<O>::builtin_value());
    members.insert(
        "all".to_string(),
        Value::Array(Rc::new(RefCell::new(Vec::new()))),
    );
    Value::Object {
        type_name: "polyline".to_string(),
        fields: Rc::new(RefCell::new(members)),
        call: None,
        value: None,
    }
}
