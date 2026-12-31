//! Power distribution (single line diagrams)
use super::*;

macro_rules! meter {
    ($x:literal) => { concat!("P -7.5 0;P 7.5 0;L -7.5 0 -3 0;L 3 0 7.5 0;C 0 0 3;T 0 0 2.2 ", $x) };
}
macro_rules! device {
    ($($x:literal)?) => { concat!("P -7.5 0;P 7.5 0;L -7.5 0 -4 0;L 4 0 7.5 0;R -4 -4 4 4;", $($x)?) };
}

#[rustfmt::skip]
pub const SYMBOLS: &[Symbol] = &[
    s("PW_DS", Power, "Disconnector", "断路器 (DS)", "DS", Other, a_contact!("L -2.5 -1 -2.5 1")),
    s("PW_LBS", Power, "Load break switch", "高圧交流負荷開閉器 (LBS)", "LBS", Other, a_contact!("L -2.5 -1 -2.5 1;C -1.9 0 0.6")),
    s("PW_PC", Power, "Fused cutout", "高圧カットアウト (PC)", "PC", Other,
        a_contact!("L -2.5 -1 -2.5 1;Z -0.98 -2.04 1.43 -1.07 0.98 0.04 -1.43 -0.93")),
    s("PW_VCB", Power, "Vacuum circuit breaker", "真空遮断器 (VCB)", "VCB", Other, a_contact!("L -3.1 0.6 -1.9 -0.6;L -3.1 -0.6 -1.9 0.6;R -4 -3 4 1.5")),
    s("PW_MCCB", Power, "Molded case circuit breaker", "配線用遮断器 (MCCB)", "MCCB", Other, a_contact!("L -3.1 0.6 -1.9 -0.6;L -3.1 -0.6 -1.9 0.6")),
    s("PW_ELCB", Power, "Earth leakage breaker", "漏電遮断器 (ELCB)", "ELCB", Other,
        a_contact!("L -3.1 0.6 -1.9 -0.6;L -3.1 -0.6 -1.9 0.6;C 3.75 0 0.8;H 3.75 -0.8 3.75 -3 0 -3 0 -1")),
    s("PW_MC", Power, "Contactor", "電磁接触器 (MC)", "MC", Other, a_contact!("A -3.1 0 0.6 0 180")),
    s("PW_THR", Power, "Thermal overload relay", "サーマルリレー (THR)", "THR", Other,
        "P -5 0;P 5 0;L -5 0 -1.25 0 -1.25 1.25 1.25 1.25 1.25 0 5 0;R -2.5 -1.25 2.5 2.25"),
    s("PW_FUSE", Power, "Power fuse", "電力ヒューズ (PF)", "PF", Other, "P -5 0;P 5 0;L -5 0 5 0;R -3 -1.25 3 1.25;L -2.2 -1.25 -2.2 1.25"),
    s("PW_LA", Power, "Lightning arrester", "避雷器 (LA)", "LA", Other,
        "P -5 0;P 5 0;L -5 0 0 0;F 1.2 0 -0.6 0.7 -0.6 -0.7;R -2.5 -1.25 2.5 1.25;L 2.5 0 5 0"),
    s("PW_CH", Power, "Cable head", "ケーブルヘッド (CH)", "", Other, "P -5 0;P 5 0;L -5 0 -1.5 0;Z -1.5 1.75 -1.5 -1.75 1.5 0;L 1.5 0 5 0"),
    s("PW_ZCT", Power, "Zero-phase current transformer", "零相変流器 (ZCT)", "ZCT", Other, "P -5 0;P 5 0;P 0 5;L -5 0 5 0;E 0 0 1.25 2.5;L 0 2.5 0 5"),
    s("PW_CT", Power, "Current transformer", "変流器 (CT)", "CT", Other, "P -5 0;P 5 0;P 0 5;L -5 0 5 0;C 0 0 2;L 0 2 0 5"),
    s("PW_VT", Power, "Voltage transformer", "計器用変圧器 (VT)", "VT", Other, "P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;C -1.2 0 1.8;C 1.2 0 1.8"),
    s("PW_TR", Power, "Power transformer", "変圧器", "T", Other, "P -7.5 0;P 7.5 0;L -7.5 0 -5 0;L 5 0 7.5 0;C -1.8 0 3.2;C 1.8 0 3.2"),
    s("PW_TR3", Power, "Transformer, three windings", "変圧器（3巻線）", "T", Other,
        "P -7.5 0;P 7.5 2.5;P 7.5 -2.5;L -7.5 0 -5 0;C -2.2 0 2.8;C 1.5 2 2.8;C 1.5 -2 2.8;L 4.25 2.5 7.5 2.5;L 4.25 -2.5 7.5 -2.5"),
    s("PW_SC", Power, "Power capacitor", "進相コンデンサ (SC)", "SC", Other,
        "P -5 0;L -5 0 -0.6 0;L -0.6 -2.5 -0.6 2.5;L 0.6 -2.5 0.6 2.5;R -3 -3.5 3 3.5"),
    s("PW_SR", Power, "Series reactor", "直列リアクトル (SR)", "SR", Other, "P -5 0;P 5 0;L -5 0 -2 0;A 0 0 2 270 180;L 0 -2 0 0 5 0"),
    s("PW_GEN", Power, "Generator", "発電機", "G", Other, "P -7.5 0;P 7.5 0;L -7.5 0 -4 0;L 4 0 7.5 0;C 0 0 4;T 0 0.8 2.5 G;A -0.7 -1.8 0.7 0 180;A 0.7 -1.8 0.7 180 360"),
    s("PW_M", Power, "Motor", "電動機", "M", Other, "P -7.5 0;L -7.5 0 -4 0;C 0 0 4;T 0 0 3 M"),
    s("PW_RECT", Power, "Rectifier", "整流器（交流→直流）", "REC", Other,
        device!("L -4 -4 4 4;A -2.7 1.8 0.6 0 180;A -1.5 1.8 0.6 180 360;L 0.9 -1.6 2.9 -1.6;L 0.9 -2.4 2.9 -2.4")),
    s("PW_INV", Power, "Inverter", "インバータ（直流→交流）", "INV", Other,
        device!("L -4 -4 4 4;L -3 2.2 -1 2.2;L -3 1.4 -1 1.4;A 1.3 -2 0.6 0 180;A 2.5 -2 0.6 180 360")),
    s("PW_VVVF", Power, "Frequency converter", "周波数変換器（インバータ盤）", "INV", Other,
        device!("L -4 -4 4 4;A -2.7 1.8 0.6 0 180;A -1.5 1.8 0.6 180 360;A 1.3 -2 0.6 0 180;A 2.5 -2 0.6 180 360")),
    s("PW_UPS", Power, "Uninterruptible power supply", "無停電電源装置 (UPS)", "UPS", Other, device!("T 0 0 2.2 UPS")),
    s("PW_PCS", Power, "Power conditioner", "パワーコンディショナ (PCS)", "PCS", Other, device!("T 0 0 2.2 PCS")),
    s("PW_PV", Power, "Solar panel", "太陽電池モジュール", "PV", Other, "P 7.5 0;L 4 0 7.5 0;R -4 -2.5 4 2.5;L -4 2.5 -1.5 0 -4 -2.5"),
    s("PW_SPD", Power, "Surge protective device", "サージ防護デバイス (SPD)", "SPD", Other, "P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;R -3 -1.75 3 1.75;T 0 0 1.8 SPD"),
    s("PW_RELAY", Power, "Protective relay (tag = number)", "保護継電器（器具番号を中に書く）", "RY", Other,
        "P -7.5 0;P 7.5 0;L -7.5 0 -3.5 0;L 3.5 0 7.5 0;C 0 0 3.5;N 0 0 2.5"),
    s("PW_W", Power, "Wattmeter", "電力計", "W", Other, meter!("kW")),
    s("PW_VAR", Power, "Varmeter", "無効電力計", "VAR", Other, meter!("var")),
    s("PW_PF", Power, "Power factor meter", "力率計", "PF", Other, "P -7.5 0;P 7.5 0;L -7.5 0 -3 0;L 3 0 7.5 0;C 0 0 3;T 0 0 1.6 cosφ"),
    s("PW_HZ", Power, "Frequency meter", "周波数計", "F", Other, meter!("Hz")),
    s("PW_WH", Power, "Watt-hour meter", "電力量計", "WH", Other, "P -7.5 0;P 7.5 0;L -7.5 0 -3 0;L 3 0 7.5 0;R -3 -3 3 3;L -3 1.8 3 1.8;T 0 -0.6 2.2 Wh"),
    s("PW_VS", Power, "Voltmeter switch", "電圧計切換開閉器 (VS)", "VS", Other, meter!("VS")),
    s("PW_AS", Power, "Ammeter switch", "電流計切換開閉器 (AS)", "AS", Other, meter!("AS")),
];
