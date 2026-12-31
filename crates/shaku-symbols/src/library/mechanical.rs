//! Mechanical drawings and welding
use super::*;

/// Tolerance frame: characteristic, value and, with `datum`, the datum letter.
macro_rules! form {
    ($x:literal) => { concat!("R 0 -3 20 3;L 6 -3 6 3;V 13 0 2.5;", $x) };
}
macro_rules! relation {
    ($x:literal) => { concat!("R 0 -3 26 3;L 6 -3 6 3;L 20 -3 20 3;V 13 0 2.5;N 23 0 2.5;", $x) };
}
/// Reference line with the symbol on the arrow side; its left end is where the arrow begins.
macro_rules! weld {
    ($x:literal) => { concat!("L 0 0 20 0;V 5 -1.7 2.5;", $x) };
}

#[rustfmt::skip]
pub const SYMBOLS: &[Symbol] = &[
    s("ME_ROUGH", Mechanical, "Surface texture, machined", "表面性状（除去加工をする）", "", Other, "L -2.02 3.5 0 0 4.33 7.5 16 7.5;L -2.02 3.5 2.02 3.5;V 10 5.8 2.5"),
    s("ME_ROUGHA", Mechanical, "Surface texture, any process", "表面性状（加工法を問わない）", "", Other, "L -2.02 3.5 0 0 4.33 7.5 16 7.5;V 10 5.8 2.5"),
    s("ME_ROUGHN", Mechanical, "Surface texture, not machined", "表面性状（除去加工をしない）", "", Other, "L -2.02 3.5 0 0 4.33 7.5 16 7.5;C 0 2.33 1.17;V 10 5.8 2.5"),
    s("ME_FIN1", Mechanical, "Finish mark, rough", "旧仕上げ記号 ▽（荒仕上げ）", "", Other, "Z 0 0 -1.73 3 1.73 3"),
    s("ME_FIN2", Mechanical, "Finish mark, medium", "旧仕上げ記号 ▽▽（並仕上げ）", "", Other, "Z -1.73 0 -3.46 3 0 3;Z 1.73 0 0 3 3.46 3"),
    s("ME_FIN3", Mechanical, "Finish mark, fine", "旧仕上げ記号 ▽▽▽（上仕上げ）", "", Other, "Z -3.46 0 -5.19 3 -1.73 3;Z 0 0 -1.73 3 1.73 3;Z 3.46 0 1.73 3 5.19 3"),
    s("ME_DATUM", Mechanical, "Datum", "データム", "", Other, "F -1.5 0 1.5 0 0 2.6;L 0 2.6 0 5;R -2.5 5 2.5 10;N 0 7.5 3"),
    s("ME_STRAIGHT", Mechanical, "Straightness", "真直度", "", Other, form!("L 1 0 5 0")),
    s("ME_FLAT", Mechanical, "Flatness", "平面度", "", Other, form!("Z 0.8 -1 3.6 -1 5.2 1 2.4 1")),
    s("ME_ROUND", Mechanical, "Roundness", "真円度", "", Other, form!("C 3 0 1.6")),
    s("ME_CYL", Mechanical, "Cylindricity", "円筒度", "", Other, form!("C 3 0 1.1;L 3.05 -2.11 4.85 1.01;L 1.15 -1.01 2.95 2.11")),
    s("ME_PROFL", Mechanical, "Profile of a line", "線の輪郭度", "", Other, form!("A 3 -0.9 1.9 0 180")),
    s("ME_PROFS", Mechanical, "Profile of a surface", "面の輪郭度", "", Other, form!("A 3 -0.9 1.9 0 180;L 1.1 -0.9 4.9 -0.9")),
    s("ME_PAR", Mechanical, "Parallelism", "平行度", "", Other, relation!("L 1.4 -1.7 3.4 1.7;L 2.6 -1.7 4.6 1.7")),
    s("ME_PERP", Mechanical, "Perpendicularity", "直角度", "", Other, relation!("L 1.2 -1.6 4.8 -1.6;L 3 -1.6 3 1.8")),
    s("ME_ANG", Mechanical, "Angularity", "傾斜度", "", Other, relation!("L 4.8 -1.6 1.2 -1.6 4.4 1.4")),
    s("ME_POS", Mechanical, "Position", "位置度", "", Other, relation!("C 3 0 1.3;L 0.9 0 5.1 0;L 3 -2.1 3 2.1")),
    s("ME_CONC", Mechanical, "Concentricity", "同心度・同軸度", "", Other, relation!("C 3 0 1.8;C 3 0 0.95")),
    s("ME_SYM", Mechanical, "Symmetry", "対称度", "", Other, relation!("L 1.8 1.1 4.2 1.1;L 0.9 0 5.1 0;L 1.8 -1.1 4.2 -1.1")),
    s("ME_RUN", Mechanical, "Circular run-out", "円周振れ", "", Other, relation!("L 1.6 -1.9 4.3 1.8;F 4.3 1.8 3 0.8 3.8 0.2")),
    s("ME_RUNT", Mechanical, "Total run-out", "全振れ", "", Other, relation!("L 2.8 -1.7 0.8 -1.7;L 0.8 -1.7 2.9 1.5;L 2.8 -1.7 4.9 1.5;F 2.9 1.5 1.75 0.6 2.5 0.1;F 4.9 1.5 3.75 0.6 4.5 0.1")),
    s("ME_WFILLET", Mechanical, "Fillet weld", "すみ肉溶接", "", Other, weld!("Z 8.5 0 8.5 -3 11.5 0")),
    s("ME_WFILLETB", Mechanical, "Fillet weld, both sides", "すみ肉溶接（両側）", "", Other, weld!("Z 8.5 0 8.5 -3 11.5 0;Z 8.5 0 8.5 3 11.5 0")),
    s("ME_WI", Mechanical, "Square butt weld", "I形開先溶接", "", Other, weld!("L 9.25 0 9.25 -3;L 10.75 0 10.75 -3")),
    s("ME_WV", Mechanical, "V butt weld", "V形開先溶接", "", Other, weld!("L 8.5 -3 10 0 11.5 -3")),
    s("ME_WX", Mechanical, "Double V butt weld", "X形開先溶接", "", Other, weld!("L 8.5 -3 11.5 3;L 8.5 3 11.5 -3")),
    s("ME_WBEVEL", Mechanical, "Bevel butt weld", "レ形開先溶接", "", Other, weld!("L 9 0 9 -3;L 9 0 11.5 -3")),
    s("ME_WK", Mechanical, "Double bevel butt weld", "K形開先溶接", "", Other, weld!("L 9 3 9 -3;L 11.5 3 9 0 11.5 -3")),
    s("ME_WU", Mechanical, "U butt weld", "U形開先溶接", "", Other, weld!("L 10 0 10 -1.2;A 10 -2.8 1.6 0 180")),
    s("ME_WSPOT", Mechanical, "Spot weld", "スポット溶接", "", Other, weld!("C 10 0 1.5")),
    s("ME_WPLUG", Mechanical, "Plug weld", "プラグ溶接", "", Other, weld!("L 8.5 0 8.5 -2.5 11.5 -2.5 11.5 0")),
    s("ME_WALL", Mechanical, "Weld all round", "全周溶接（矢の折れ目に置く）", "", Other, "C 0 0 1.25"),
    s("ME_WSITE", Mechanical, "Site weld", "現場溶接（矢の折れ目に置く）", "", Other, "L 0 0 0 5;F 0 5 2.6 4 0 3"),
    s("ME_PROJ3", Mechanical, "Third angle projection", "第三角法", "", Other,
        "C -5 0 2.5;C -5 0 1.25;Z 1.5 1.25 8.5 2.5 8.5 -2.5 1.5 -1.25;L -8.5 0 -6.5 0;L -3.5 0 -1.5 0;L -5.5 0 -4.5 0;L -5 -3.5 -5 -1.5;L -5 1.5 -5 3.5;L -5 -0.5 -5 0.5;L 0.5 0 4 0;L 4.6 0 5.4 0;L 6 0 9.5 0"),
    s("ME_PROJ1", Mechanical, "First angle projection", "第一角法", "", Other,
        "C 5 0 2.5;C 5 0 1.25;Z -8.5 1.25 -1.5 2.5 -1.5 -2.5 -8.5 -1.25;L 8.5 0 6.5 0;L 3.5 0 1.5 0;L 5.5 0 4.5 0;L 5 -3.5 5 -1.5;L 5 1.5 5 3.5;L 5 -0.5 5 0.5;L -9.5 0 -6 0;L -5.4 0 -4.6 0;L -4 0 -0.5 0"),
    s("ME_BALLOON", Mechanical, "Item number (tag inside)", "照合番号（番号を中に書く）", "", Other, "C 0 0 4;N 0 0 3.5"),
    s("ME_REV", Mechanical, "Revision mark (tag inside)", "改訂記号（番号を中に書く）", "", Other, "Z 0 3.2 -2.77 -1.6 2.77 -1.6;N 0 -0.1 2.2"),
    s("ME_CUT", Mechanical, "End of a cutting plane", "切断線の端（矢印は見る方向）", "", Other, "L -3 0 3 0;L 0 0 0 5;F 0 6.5 -0.7 4 0.7 4;N 3 4.5 3.5"),
    s("ME_CBORE", Mechanical, "Counterbore", "深ざぐり（穴の指示）", "", Other, "L -1.75 1.25 -1.75 -1.25 1.75 -1.25 1.75 1.25"),
    s("ME_CSINK", Mechanical, "Countersink", "皿ざぐり（穴の指示）", "", Other, "L -1.75 1.25 0 -1.25 1.75 1.25"),
    s("ME_DEPTH", Mechanical, "Depth of a hole", "穴の深さ（穴の指示）", "", Other, "L -1.5 1.5 1.5 1.5;L 0 1.5 0 -1.5;F 0 -1.5 -0.6 0 0.6 0"),
    s("ME_TAPER", Mechanical, "Taper", "テーパ", "", Other, "Z -3 1.25 3 0 -3 -1.25;L 3 0 4.5 0;L -4.5 0 -3 0;V 0 3 2.5"),
    s("ME_COG", Mechanical, "Centre of gravity", "重心", "", Other,
        "C 0 0 2;F 0 0 2 0 1.85 0.77 1.41 1.41 0.77 1.85 0 2;F 0 0 -2 0 -1.85 -0.77 -1.41 -1.41 -0.77 -1.85 0 -2"),
];
