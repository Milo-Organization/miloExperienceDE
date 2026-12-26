//! The spark: a signature of someone who helped to build this desktop. It has the
//! shape of the Claude logo, and shows up after seven clicks on Milo in Info.

use uno::outline::Step;

/// The color of the spark, in every scheme.
pub const COLOR: u32 = 0x00D9_7757;
/// How far the longest ray reaches, in the unit of `RAYS`.
pub const REACH: i64 = 1024;

/// Every ray: two corners on the way out, the bend of its tip, and two corners
/// on the way back. They overlap in the middle.
#[rustfmt::skip]
const RAYS: [[(i16, i16); 5]; 13] = [
    [(-61, 27), (-19, -935), (74, -1052), (149, -924), (57, 35)],
    [(-67, -4), (371, -781), (506, -843), (515, -694), (35, 57)],
    [(-58, -34), (737, -560), (886, -553), (826, -417), (5, 67)],
    [(-35, -57), (883, -146), (1011, -71), (895, 22), (-27, 61)],
    [(-11, -66), (932, 214), (1023, 332), (880, 374), (-48, 47)],
    [(22, -63), (634, 557), (656, 704), (511, 671), (-64, 18)],
    [(48, -47), (347, 847), (302, 989), (186, 896), (-66, -12)],
    [(63, -22), (-37, 863), (-137, 973), (-203, 840), (-55, -39)],
    [(66, 8), (-451, 819), (-590, 874), (-591, 726), (-32, -59)],
    [(54, 39), (-692, 447), (-839, 428), (-768, 297), (0, -67)],
    [(31, 59), (-952, 84), (-1075, 0), (-952, -84), (31, -59)],
    [(-3, 67), (-805, -368), (-869, -502), (-721, -513), (56, -36)],
    [(-37, 56), (-520, -765), (-506, -914), (-373, -847), (67, -2)],
];

/// The outline, where `place` turns a point of `RAYS` into 1/64 pixels.
pub fn steps(place: impl Fn(i64, i64) -> (i32, i32) + Clone) -> impl Iterator<Item = Step> + Clone {
    RAYS.iter().flat_map(move |ray| {
        let at = ray.map(|(x, y)| place(x.into(), y.into()));
        [
            Step::Move(at[0].0, at[0].1),
            Step::Line(at[1].0, at[1].1),
            Step::Curve(at[2].0, at[2].1, at[3].0, at[3].1),
            Step::Line(at[4].0, at[4].1),
        ]
    })
}
