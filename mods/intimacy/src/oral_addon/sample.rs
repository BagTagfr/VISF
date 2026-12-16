//! Same live, locked skeleton and remap lifetime as VISF's FK pass.
use super::{Quat, Serialize, Vec3};
use crate::rva::{is_valid_ptr, rd};

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub(super) struct Transform {
    q_xyzw: [f32; 4],
    t: [f32; 3],
    s: [f32; 3],
}
#[derive(Serialize, Clone, Copy)]
pub(super) struct Mouth {
    pub(super) jaw_local: Option<Transform>,
    jaw_head: Option<[f32; 3]>,
    target_head: [f32; 3],
    target_object: [f32; 3],
    target_world: [f32; 3],
}
fn a(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}
fn v(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}
struct View {
    local: usize,
    obj: usize,
    remap: usize,
    total: i32,
    count: i32,
}
impl View {
    unsafe fn get(skel: usize) -> Option<Self> {
        unsafe {
            let local = rd::<usize>(skel)?;
            let total = rd::<i32>(skel + 0x1D4)?;
            let count = rd::<i32>(skel + 0x1D8)?;
            if !is_valid_ptr(local)
                || !(1..=i16::MAX as i32).contains(&count)
                || !(1..=u16::MAX as i32).contains(&total)
            {
                return None;
            }
            Some(Self {
                local,
                obj: local + count as usize * 0x30 + 0x30,
                remap: local + count as usize * 0x60 + 0x30,
                total,
                count,
            })
        }
    }
    unsafe fn transform(&self, id: i32, object: bool) -> Option<Transform> {
        if !(0..self.total).contains(&id) {
            return None;
        }
        let slot = unsafe { rd::<i16>(self.remap + id as usize * 2)? } as i32;
        if !(0..self.count).contains(&slot) {
            return None;
        }
        let p = (if object { self.obj } else { self.local }) + slot as usize * 0x30;
        let t = unsafe {
            Transform {
                q_xyzw: rd(p)?,
                t: rd(p + 0x10)?,
                s: rd(p + 0x20)?,
            }
        };
        t.t.iter()
            .chain(&t.q_xyzw)
            .chain(&t.s)
            .all(|x| x.is_finite())
            .then_some(t)
    }
}
pub(super) unsafe fn read_chain(
    skel: usize,
    mut ids: impl ExactSizeIterator<Item = i32>,
) -> Option<([i32; 6], [f32; 5])> {
    if ids.len() != 6 {
        return None;
    }
    let view = unsafe { View::get(skel)? };
    let mut indices = [0; 6];
    let mut prev = Vec3::ZERO;
    let mut result = [0.; 5];
    for i in 0..6 {
        let id = ids.next()?;
        if indices[..i].contains(&id) {
            return None;
        }
        indices[i] = id;
        let current = v(unsafe { view.transform(id, true)? }.t);
        if i > 0 {
            let length = current.dist(prev);
            if !length.is_finite() || length <= 0. {
                return None;
            }
            result[i - 1] = length;
        }
        prev = current;
    }
    Some((indices, result))
}
pub(super) unsafe fn read_mouth(
    skel: usize,
    id: Option<i32>,
    hq: Quat,
    ht: Vec3,
    obj: Vec3,
    world: Vec3,
) -> Option<Mouth> {
    let view = unsafe { View::get(skel)? };
    let head = |p: Vec3| a(hq.conj().rotate_vec(p.sub(ht)));
    let jaw_local = id.and_then(|j| unsafe { view.transform(j, false) });
    let jaw_head = id
        .and_then(|j| unsafe { view.transform(j, true) })
        .map(|t| head(v(t.t)));
    let target_head = head(obj);
    if !target_head
        .into_iter()
        .chain(a(world))
        .chain(a(obj))
        .all(f32::is_finite)
    {
        return None;
    }
    Some(Mouth {
        jaw_local,
        jaw_head,
        target_head,
        target_object: a(obj),
        target_world: a(world),
    })
}
