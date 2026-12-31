//! Air conditioning, plumbing and fire protection
use super::*;

macro_rules! damper {
    ($($x:literal)?) => { concat!("P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;R -3 -2 3 2;", $($x)?) };
}
macro_rules! fire_round {
    ($($x:literal)?) => { concat!("P 0 0;C 0 0 2.5;", $($x)?) };
}

#[rustfmt::skip]
pub const SYMBOLS: &[Symbol] = &[
    s("HV_VD", Service, "Volume damper", "風量調節ダンパ (VD)", "", Other, damper!("L -3 -2 3 2;T 0 3.5 2 VD")),
    s("HV_FD", Service, "Fire damper", "防火ダンパ (FD)", "", Other, damper!("L -3 -2 3 2;T 0 3.5 2 FD")),
    s("HV_SD", Service, "Smoke damper", "防煙ダンパ (SD)", "", Other, damper!("L -3 -2 3 2;T 0 3.5 2 SD")),
    s("HV_SFD", Service, "Smoke and fire damper", "防煙防火ダンパ (SFD)", "", Other, damper!("L -3 -2 3 2;T 0 3.5 2 SFD")),
    s("HV_MD", Service, "Motorised damper", "モータダンパ (MD)", "", Other, damper!("L -3 -2 3 2;L 0 2 0 3;C 0 4.75 1.75;T 0 4.75 1.8 M")),
    s("HV_CD", Service, "Backdraft damper", "逆流防止ダンパ (CD)", "", Other, damper!("L -1.5 2 1.5 -2;F 1.5 -2 0.2 -1.2 1.1 -0.5;T 0 3.5 2 CD")),
    s("HV_VAV", Service, "Variable air volume unit", "変風量ユニット (VAV)", "VAV", Other, damper!("T 0 0 2 VAV")),
    s("HV_FLEX", Service, "Flexible duct connector", "たわみ継手（キャンバス継手）", "", Other, "P -5 0;P 5 0;L -5 0 -2 0;L 2 0 5 0;R -2 -2 2 2;L -2 -2 -0.67 2 0.67 -2 2 2"),
    s("HV_ANEMO", Service, "Ceiling diffuser, round", "天井吹出口（アネモ・丸形）", "", Other, "P 0 0;C 0 0 1;C 0 0 2;C 0 0 3;L -3 0 -1 0;L 1 0 3 0;L 0 1 0 3;L 0 -3 0 -1"),
    s("HV_DIFF", Service, "Ceiling diffuser, square", "天井吹出口（角形）", "", Other, "P 0 0;R -3 -3 3 3;R -1.5 -1.5 1.5 1.5;L -3 -3 -1.5 -1.5;L 3 3 1.5 1.5;L -3 3 -1.5 1.5;L 3 -3 1.5 -1.5"),
    s("HV_LINE", Service, "Line diffuser", "線状吹出口（ブリーズライン）", "", Other, "P 0 0;R -7.5 -1 7.5 1;L -7.5 0 7.5 0"),
    s("HV_RA", Service, "Return air grille", "吸込口", "", Other, "P 0 0;R -3 -3 3 3;L -3 -3 3 3"),
    s("HV_EA", Service, "Exhaust air grille", "排気口", "", Other, "P 0 0;R -3 -3 3 3;L -3 -3 3 3;L -3 3 3 -3"),
    s("HV_VC", Service, "Vent cap", "ベントキャップ", "", Other, "P -2.5 0;L -2.5 0 0 0;L 0 -2 0 2;A 0 0 2 270 90"),
    s("HV_FCU", Service, "Fan coil unit", "ファンコイルユニット (FCU)", "FCU", Other, "P -5 0;P 5 0;R -5 -2.5 5 2.5;L 0 -2.5 0 2.5;C -2.5 0 1.5;L 0 -2.5 5 2.5"),
    s("HV_AHU", Service, "Air handling unit", "空気調和機 (AHU)", "AHU", Other, "P -10 0;P 10 0;R -10 -4 10 4;L -5 -4 -5 4;L 2 -4 2 4;L -10 -4 -5 4;L -5 -4 2 4;C 6 0 2.5;Z 5 1.8 5 -1.8 8.2 0"),
    s("HV_CASS", Service, "Ceiling cassette unit", "天井カセット形エアコン（4方向）", "AC", Other, "P 0 0;R -4 -4 4 4;R -2 -2 2 2;L -2 3 2 3;L -2 -3 2 -3;L -3 -2 -3 2;L 3 -2 3 2"),
    s("HV_WALL", Service, "Wall mounted unit", "壁掛形エアコン（室内機）", "AC", Other, "P 0 0;R -4 -2 4 0;L -4 -1.4 4 -1.4;F 0 -3.6 -0.8 -2.4 0.8 -2.4"),
    s("HV_OUT", Service, "Outdoor unit", "室外機", "OU", Other, "P 0 0;R -4 -3.5 4 0;C 1 -1.75 1.4;L 0 -1.75 2 -1.75;L 1 -2.75 1 -0.75"),
    s("HV_FANC", Service, "Ceiling exhaust fan", "天井換気扇", "FE", Other, "P 0 0;R -3 -3 3 3;C 0 0 2.2;A 1 0 1 0 180;A 1 0 1 180 360;A -1 0 1 0 180;A -1 0 1 180 360"),
    s("HV_THERMO", Service, "Room thermostat", "サーモスタット", "", Other, "P 0 0;C 0 0 2.5;T 0 0 2.5 T"),
    s("HV_REMOTE", Service, "Remote controller", "リモコンスイッチ", "", Other, "P 0 0;R -2 -2 2 2;T 0 0 2.2 R"),
    s("HV_TAP", Service, "Tap, cold water", "給水栓", "", Other, "P 0 0;C 0 0 1;L 0 1 0 2.5;L -1.5 2.5 1.5 2.5"),
    s("HV_HTAP", Service, "Tap, hot water", "給湯栓", "", Other, "P 0 0;D 0 0 1;L 0 1 0 2.5;L -1.5 2.5 1.5 2.5"),
    s("HV_MIX", Service, "Mixing tap", "混合水栓", "", Other, "P -2.5 0;P 2.5 0;L -2.5 0 2.5 0;C -1.25 0 0.9;D 1.25 0 0.9;L 0 0 0 2.5;L -1.5 2.5 1.5 2.5"),
    s("HV_SHOWER", Service, "Shower", "シャワー", "", Other, "P 0 5;L 0 5 0 1.5;Z 0 1.5 -1.75 0 1.75 0;H -1.2 -0.6 -1.8 -3;H 0 -0.6 0 -3;H 1.2 -0.6 1.8 -3"),
    s("HV_FDR", Service, "Floor drain", "床排水金物（排水トラップ）", "", Other, "P 0 0;C 0 0 2.5;C 0 0 1.2;L -2.5 0 -1.2 0;L 1.2 0 2.5 0;L 0 1.2 0 2.5;L 0 -2.5 0 -1.2"),
    s("HV_CO", Service, "Cleanout", "掃除口", "", Other, "P -2.5 0;L -2.5 0 0 0;L 0 -1.5 0 1.5;L 0.8 -1.5 0.8 1.5"),
    s("HV_TRAPU", Service, "Trap", "排水トラップ", "", Other, "P -2.5 2.5;P 5 0;L -2.5 2.5 -2.5 0;A -1.25 0 1.25 180 360;A 1.25 0 1.25 0 180;L 2.5 0 5 0"),
    s("HV_VENT", Service, "Vent terminal", "通気口（通気管端部）", "", Other, "P 0 -5;L 0 -5 0 0;L -2 0 0 2 2 0"),
    s("HV_PIT", Service, "Inspection chamber", "ます（汚水・雑排水）", "", Other, "P 0 0;C 0 0 3;C 0 0 2.3"),
    s("HV_RAINPIT", Service, "Rainwater pit", "雨水ます", "", Other, "P 0 0;R -3 -3 3 3;L -3 -3 3 3;L -3 3 3 -3"),
    s("HV_METER", Service, "Water meter", "量水器", "", Other, "P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;R -3 -2 3 2;T 0 0 2.5 M"),
    s("HV_GMETER", Service, "Gas meter", "ガスメータ", "", Other, "P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;R -3 -2 3 2;T 0 0 2.5 G"),
    s("HV_GCOCK", Service, "Gas cock", "ガス栓", "", Other, "P -2.5 0;L -2.5 0 -1.5 0;C 0 0 1.5;L 0 -1.5 0 1.5"),
    s("HV_WH", Service, "Water heater", "給湯器", "WH", Other, "P -2.5 -5;P 0 -5;P 2.5 -5;R -4 -2.5 4 5;L -2.5 -5 -2.5 -2.5;L 0 -5 0 -2.5;L 2.5 -5 2.5 -2.5;T 0 1.5 2.5 WH"),
    s("HV_SPR", Service, "Sprinkler head", "スプリンクラーヘッド（閉鎖形）", "", Other, fire_round!("D 0 0 0.8")),
    s("HV_SPRO", Service, "Sprinkler head, open", "スプリンクラーヘッド（開放形）", "", Other, fire_round!("C 0 0 0.8")),
    s("HV_HYD", Service, "Indoor hydrant", "屋内消火栓箱", "", Other, "P 0 0;R -4 -3 4 0;L -4 -3 4 0;F -4 -3 4 -3 4 0"),
    s("HV_OHYD", Service, "Outdoor hydrant", "屋外消火栓", "", Other, fire_round!("T 0 0 2.5 H")),
    s("HV_SIAM", Service, "Fire department connection", "送水口", "", Other, "P 0 -5;L 0 -5 0 -2;L 0 -2 -2 0 -2 1.5;L 0 -2 2 0 2 1.5;L -3 1.5 -1 1.5;L 1 1.5 3 1.5"),
    s("HV_ALARM", Service, "Alarm valve", "自動警報弁（アラーム弁）", "", Other, "P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;C 0 0 3;Z -2 1.5 2 -1.5 2 1.5 -2 -1.5"),
    s("HV_EXT", Service, "Fire extinguisher", "消火器", "", Other, "P 0 0;Z 0 2.6 -2.5 -1.8 2.5 -1.8;T 0 -0.5 2 E"),
];
