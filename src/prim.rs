//! Tipe dasar gambar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);
pub const CLEAR: Color = Color(0, 0, 0, 0);
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum BorderStyle { None, Hidden, Solid, Dashed, Dotted, Double, Groove, Ridge, Inset, Outset }
pub struct Shadow { pub x: f32, pub y: f32, pub blur: f32, pub spread: f32, pub color: Color, pub inset: bool }
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn union(&self, o: &Rect) -> Rect { let x = self.x.min(o.x); let y = self.y.min(o.y); Rect { x, y, w: (self.x + self.w).max(o.x + o.w) - x, h: (self.y + self.h).max(o.y + o.h) - y } }
    pub fn inter(&self, o: &Rect) -> Rect { let x = self.x.max(o.x); let y = self.y.max(o.y); Rect { x, y, w: ((self.x + self.w).min(o.x + o.w) - x).max(0.0), h: ((self.y + self.h).min(o.y + o.h) - y).max(0.0) } }
}
