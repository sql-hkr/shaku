//! Symbols on architectural drawings
use super::*;

#[rustfmt::skip]
pub const SYMBOLS: &[Symbol] = &[
    s("AR_NORTH", Building, "North arrow", "方位", "", Other, "C 0 0 5;F 0 5 -1.75 -4.68 0 -3;Z 0 5 1.75 -4.68 0 -3;T 0 7 3 N"),
    s("AR_GRID", Building, "Grid line number (tag inside)", "通り芯記号（名前を中に書く）", "", Other, "C 0 0 4;N 0 0 3"),
    s("AR_LEVEL", Building, "Level mark", "レベル記号", "", Other, "F 0 0 -1.5 2.5 1.5 2.5;L -1.5 2.5 16 2.5;N 8.5 4.2 2.5;V 8.5 0.9 2.5"),
    s("AR_SECTION", Building, "Section mark", "断面記号（切断位置）", "", Other, "C 0 0 4;L -4 0 4 0;F -2.83 2.83 0 5.66 2.83 2.83 2 3.46 1 3.87 0 4 -1 3.87 -2 3.46;N 0 1.6 2.2;V 0 -1.6 2.2"),
    s("AR_ELEV", Building, "Interior elevation mark", "展開図の方向記号", "", Other, "Z 0 5.5 5.5 0 0 -5.5 -5.5 0;L -2.75 -2.75 2.75 2.75;L -2.75 2.75 2.75 -2.75;T 0 2.9 2 A;T 2.9 0 2 B;T 0 -2.9 2 C;T -2.9 0 2 D"),
    s("AR_DETAIL", Building, "Detail mark", "詳細図の参照記号", "", Other, "C 0 0 4;L -4 0 4 0;N 0 1.7 2.2;V 0 -1.7 2.2"),
    s("AR_OPENING", Building, "Door and window number", "建具記号", "", Other, "Z -2.3 4 2.3 4 4.6 0 2.3 -4 -2.3 -4 -4.6 0;L -4.6 0 4.6 0;N 0 1.8 2.2;V 0 -1.8 2.2"),
    s("AR_ROOM", Building, "Room name plate", "室名札", "", Other, "R -12 -4 12 4;L -12 -0.5 12 -0.5;N 0 1.75 2.5;V 0 -2.25 2"),
    s("AR_UP", Building, "Direction of stairs, up", "階段・スロープの昇り矢印", "", Other, "C 0 0 0.75;L 0.75 0 20 0;L 18 1 20 0 18 -1;T -3 0 2.5 UP"),
    s("AR_DN", Building, "Direction of stairs, down", "階段・スロープの降り矢印", "", Other, "C 0 0 0.75;L 0.75 0 20 0;L 18 1 20 0 18 -1;T -3 0 2.5 DN"),
    s("AR_SLOPE", Building, "Roof pitch", "屋根勾配", "", Other, "Z -5 0 5 0 5 4;T 0 -1.8 2.2 10;V 7 2 2.2"),
    s("AR_FALL", Building, "Fall of a floor", "水勾配", "", Other, "L -7.5 0 7.5 0;F 7.5 0 5.5 0.7 5.5 -0.7;N 0 -1.8 2.2;V 0 1.8 2.2"),
    s("AR_BREAK", Building, "Break line", "破断線", "", Other, "L -10 0 -1.5 0 -0.75 3 0.75 -3 1.5 0 10 0"),
    s("AR_ENTRY", Building, "Entrance", "出入口", "", Other, "F 0 0 -2 -3.5 2 -3.5"),
    s("AR_BM", Building, "Bench mark", "ベンチマーク (BM)", "", Other,
        "C 0 0 2.5;F 0 0 2.5 0 2.31 0.96 1.77 1.77 0.96 2.31 0 2.5;F 0 0 -2.5 0 -2.31 -0.96 -1.77 -1.77 -0.96 -2.31 0 -2.5;L -4 0 4 0;L 0 -4 0 4"),
    s("AR_POINT", Building, "Boundary point", "境界点", "", Other, "C 0 0 1.25;L -2.5 0 2.5 0;L 0 -2.5 0 2.5"),
];
