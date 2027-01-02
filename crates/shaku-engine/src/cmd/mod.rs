//! All commands. Each is a function over [`Io`]; the table gives its names.
mod annotate;
mod arrange;
mod draw;
mod layout;
mod manage;
mod modify;
mod notes;
mod openings;
mod organize;
mod reshape;
mod schematic;
mod select;
mod shapes;

pub use layout::{next_name, ratio};
pub use manage::{Clip, PAPERS, attach_block, delete_layer, describe, drawing, set_current};
pub use schematic::part_rows;

use crate::i18n::tr;
use crate::io::{Io, Res};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    File,
    Edit,
    Draw,
    Modify,
    Annotate,
    Layer,
    Schematic,
    View,
    Inquiry,
}

impl Group {
    pub const ALL: [Group; 9] = [
        Group::File,
        Group::Edit,
        Group::Draw,
        Group::Modify,
        Group::Annotate,
        Group::Layer,
        Group::Schematic,
        Group::View,
        Group::Inquiry,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Group::File => "File",
            Group::Edit => "Edit",
            Group::Draw => "Draw",
            Group::Modify => "Modify",
            Group::Annotate => "Annotate",
            Group::Layer => "Layers",
            Group::Schematic => "Schematic",
            Group::View => "View",
            Group::Inquiry => "Utilities",
        }
    }
}

pub struct Command {
    pub name: &'static str,
    /// Short forms and Japanese names.
    pub alias: &'static [&'static str],
    pub group: Group,
    /// English label, the translation key.
    pub label: &'static str,
    /// Order of the answers, for scripts and the MCP server.
    pub usage: &'static str,
    pub(crate) run: fn(&mut Io) -> Res,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl PartialEq for Command {
    fn eq(&self, other: &Command) -> bool {
        self.name == other.name
    }
}

impl Command {
    pub fn title(&self) -> &'static str {
        tr(self.label)
    }
    /// The shortest way to type it, if that is shorter than the name.
    pub fn short(&self) -> Option<&'static str> {
        self.alias.iter().copied().filter(|a| a.is_ascii() && a.len() < self.name.len()).min_by_key(|a| a.len())
    }
}

/// By name or alias, whatever the case.
pub fn find(name: &str) -> Option<&'static Command> {
    let n = if name == "." { name.into() } else { name.trim_start_matches(['_', '\'', '-', '.']).to_uppercase() };
    COMMANDS.iter().find(|c| c.name == n).or_else(|| COMMANDS.iter().find(|c| c.alias.contains(&n.as_str())))
}

/// Commands somebody may have meant.
pub fn similar(name: &str) -> Vec<&'static Command> {
    let n = name.trim_start_matches(['_', '\'', '-', '.']).to_uppercase();
    let mut v: Vec<(usize, &Command)> = COMMANDS
        .iter()
        .filter_map(|c| {
            let names = std::iter::once(&c.name).chain(c.alias).filter(|a| a.len() > 2);
            let words = || c.label.to_uppercase().split(' ').any(|w| w == n);
            let d = names.map(|a| if a.starts_with(&n) || n.starts_with(a) { 1 } else { distance(a, &n) }).min()?;
            let d = if words() { 1 } else { d };
            (d <= 2 && d * 2 < n.chars().count().max(3)).then_some((d, c))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).take(3).collect()
}

/// Letters to add, drop, change or swap.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let mut m = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + (a[i - 1] != b[j - 1]) as usize);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    m = m.min(d[i - 2][j - 2] + 1);
                }
                m
            };
        }
    }
    d[a.len()][b.len()]
}

const fn c(
    name: &'static str,
    alias: &'static [&'static str],
    group: Group,
    label: &'static str,
    usage: &'static str,
    run: fn(&mut Io) -> Res,
) -> Command {
    Command { name, alias, group, label, usage, run }
}

fn nothing(_: &mut Io) -> Res {
    Ok(())
}

use Group::*;

#[rustfmt::skip]
pub static COMMANDS: &[Command] = &[
    c("LINE", &["L", "線", "線分"], Draw, "Line", "point point … [C]", draw::line),
    c("PLINE", &["PL", "ポリライン", "連続線"], Draw, "Polyline", "point point … [C] (A = arcs, L = lines, W width)", draw::pline),
    c("CIRCLE", &["C", "円"], Draw, "Circle", "center radius | center D diameter | 2P p p | 3P p p p | T pick pick radius | TTT pick pick pick", draw::circle),
    c("ARC", &["A", "円弧"], Draw, "Arc", "start through end | start C center end | start E end R radius | C center start end (end: point, A angle, L chord) | _ end (goes on)", draw::arc),
    c("RECTANG", &["REC", "RECTANGLE", "RECT", "矩形", "四角", "長方形"], Draw, "Rectangle", "[F radius | C d1 d2 | W width] corner [R angle] corner|D length width", draw::rectangle),
    c("POLYGON", &["POL", "多角形", "ポリゴン"], Draw, "Polygon", "sides center I|C radius | sides E p p", draw::polygon),
    c("ELLIPSE", &["EL", "楕円"], Draw, "Ellipse", "axis_end axis_end other_half_axis | C center axis_end other_half_axis | A … start_angle end_angle", draw::ellipse),
    c("SPLINE", &["SPL", "スプライン", "曲線"], Draw, "Spline", "[CV (control points)] point point … [C]", draw::spline),
    c("MLINE", &["ML", "DL", "WALL", "2線", "二重線", "壁", "DLINE", "マルチライン"], Draw, "Multiline", "[S width] point point … [C]", draw::mline),
    c("POINT", &["PO", "点"], Draw, "Point", "point …", draw::point),
    c("DIVIDE", &["DIV", "ディバイダ"], Draw, "Divide", "pick [B block Y|N] segments; points or blocks", draw::divide),
    c("MEASURE", &["ME", "メジャー"], Draw, "Measure", "pick [B block Y|N] length; from the end nearer to the pick", draw::measure),
    c("DOOR", &["ドア", "扉", "開き戸"], Draw, "Door in a wall", "middle width N|S|E|W(opens to) N|S|E|W(hinge end)", openings::door),
    c("WINDOW", &["窓", "引違い窓"], Draw, "Window in a wall", "middle_of_opening width; cuts the wall there", openings::window),
    c("HATCH", &["H", "BH", "BHATCH", "ハッチ", "ハッチング"], Draw, "Hatch", "[P pattern scale angle | P SOLID] inside_point … | S select _", draw::hatch),
    c("XLINE", &["XL", "構築線"], Draw, "Construction line", "point through_point … | H|V point … | A angle point … | B vertex point point … | O distance pick side_point …", shapes::xline),
    c("RAY", &["放射線"], Draw, "Ray", "start through_point …", shapes::ray),
    c("DONUT", &["DO", "ドーナツ"], Draw, "Donut", "inside_diameter outside_diameter center …", shapes::donut),
    c("REVCLOUD", &["雲マーク"], Draw, "Revision cloud", "[A arc_length] corner corner | P point point … _ | O pick", shapes::revcloud),
    c("WIPEOUT", &["ワイプアウト"], Draw, "Wipeout", "point point … _ (hides what is behind) | P pick Y|N", shapes::wipeout),
    c("BOUNDARY", &["BO", "境界作成"], Draw, "Boundary", "inside_point …", shapes::boundary),
    c("BREAKLINE", &["破断線"], Draw, "Break line", "[S size] point point", shapes::break_line),

    c("ERASE", &["E", "DEL", "DELETE", "消去", "削除"], Modify, "Erase", "select _", modify::erase),
    c("MOVE", &["M", "移動"], Modify, "Move", "select _ base target", modify::move_),
    c("COPY", &["CO", "CP", "複写", "コピー"], Modify, "Copy", "select _ base target …", modify::copy),
    c("ROTATE", &["RO", "回転"], Modify, "Rotate", "select _ base [C] angle", modify::rotate),
    c("SCALE", &["SC", "尺度変更", "拡大縮小"], Modify, "Scale", "select _ base [C] factor", modify::scale),
    c("MIRROR", &["MI", "鏡像", "反転"], Modify, "Mirror", "select _ p1 p2 Y|N (Y erases the original)", modify::mirror),
    c("OFFSET", &["O", "オフセット", "複線"], Modify, "Offset", "distance pick side_point …", modify::offset),
    c("TRIM", &["TR", "トリム", "切取"], Modify, "Trim", "pick_part_to_remove …", modify::trim),
    c("EXTEND", &["EX", "延長", "伸縮"], Modify, "Extend", "pick_near_end …", modify::extend),
    c("FILLET", &["F", "フィレット", "丸面"], Modify, "Fillet", "[R radius] pick pick", modify::fillet),
    c("CHAMFER", &["CHA", "面取り", "面取"], Modify, "Chamfer", "[D d1 d2] pick pick", modify::chamfer),
    c("STRETCH", &["S", "ストレッチ", "パラメトリック"], Modify, "Stretch", "corner corner base target", modify::stretch),
    c("ARRAY", &["AR", "配列", "配列複写"], Modify, "Array", "select _ R rows columns row_spacing column_spacing | select _ P center count angle Y|N", modify::array),
    c("BREAK", &["BR", "部分削除"], Modify, "Break", "pick second_point | pick F first_point second_point", modify::break_),
    c("JOIN", &["J", "結合", "連結"], Modify, "Join", "select _", modify::join),
    c("PEDIT", &["PE", "ポリライン編集"], Modify, "Edit polyline", "pick C|O|J select _|W width|S|D|R … (S spline, D straight, R reverse) | pick E vertex M|I point | pick E vertex R|S", reshape::pedit),
    c("LENGTHEN", &["LEN", "長さ変更"], Modify, "Lengthen", "DE delta | P percent | T total | DY, then pick_near_end …", reshape::lengthen),
    c("REVERSE", &["方向反転"], Modify, "Reverse", "select _", reshape::reverse),
    c("BLEND", &["ブレンド曲線"], Modify, "Blend curves", "pick_near_end pick_near_end", reshape::blend),
    c("BREAKATPOINT", &["点で部分削除"], Modify, "Break at point", "pick point", modify::break_at_point),
    c("EXTRIM", &["境界でトリム"], Modify, "Trim to an outline", "pick_closed side_point", reshape::extrim),
    c("ARRAYPATH", &["パス配列複写"], Modify, "Path array", "select _ path count|D distance Y|N (Y turns them)", reshape::array_along),
    c("NCOPY", &["ネストを複写"], Modify, "Copy nested objects", "pick … _ base target|_", reshape::ncopy),
    c("CHSPACE", &["空間変更"], Modify, "Change space", "on a layout: select _ (they go to the model)", reshape::change_space),
    c("HATCHEDIT", &["HE", "ハッチング編集"], Modify, "Edit hatch", "select _ SOLID | select _ pattern scale angle", modify::edit_hatch),
    c("SETBYLAYER", &["BYLAYERに設定"], Modify, "Set to ByLayer", "select _", reshape::set_by_layer),
    c("TEXTTOFRONT", &["注釈を前面に"], Modify, "Annotations to front", "", modify::text_to_front),
    c("HATCHTOBACK", &["ハッチングを背面に"], Modify, "Hatches to back", "", modify::hatch_to_back),
    c("OOPS", &["オブジェクト復活"], Modify, "Restore erased objects", "", modify::oops),
    c("EXPLODE", &["X", "分解", "BURST"], Modify, "Explode", "select _", modify::explode),
    c("ALIGN", &["AL", "位置合わせ"], Modify, "Align to points", "select _ from to [from to Y|N (Y scales)]", modify::align),
    c("OVERKILL", &["重複オブジェクト削除", "重複削除"], Modify, "Delete duplicate objects", "select _ [O tolerance] [T Y|N overlaps] [E Y|N end to end] _", modify::overkill),
    c("DRAWORDER", &["DR", "表示順序"], Modify, "Draw order", "select _ F|B (front, back) | select _ A|U select _ (above, under)", modify::draw_order),
    c("ARRANGE", &["ALIGNEDGES", "整列"], Modify, "Align", "select _ L|C|R|T|M|B _|pick", arrange::arrange),
    c("DISTRIBUTE", &["DISTR", "等間隔", "均等配置"], Modify, "Distribute", "select _ H|V _|gap|C", arrange::distribute),
    c("WALLJOIN", &["HOURAKU", "包絡", "包絡処理"], Modify, "Join walls", "corner corner", arrange::join_walls),
    c("MATCHPROP", &["MA", "プロパティコピー", "属性取得"], Modify, "Match properties", "pick select _", modify::matchprop),
    c("CHPROP", &["CH", "CHANGE", "属性変更"], Modify, "Change properties", "select _ C color | LA layer | LT linetype | S ltscale | LW weight …", modify::chprop),

    c("TEXT", &["DT", "文字", "文字記入"], Annotate, "Single line text", "[J L|C|R|TL|TC|TR|ML|MC|MR|BL|BC|BR] point height angle \"text\"", annotate::text),
    c("MTEXT", &["T", "MT", "複数行文字", "段落文字", "マルチテキスト"], Annotate, "Multiline text", "corner [H height] [J TL|MC|…] [R angle] corner|W width \"line\" \"line\" …; wraps at the width", annotate::mtext),
    c("TEXTEDIT", &["ED", "文字編集", "DDEDIT", "TEDIT"], Annotate, "Edit text", "pick \"text\"", annotate::edit_text),
    c("SCALETEXT", &["文字尺度変更"], Annotate, "Scale text", "select _ E|BL|MC|… height | … P paper_mm | … S factor (E keeps the point of each text)", reshape::scale_text),
    c("JUSTIFYTEXT", &["文字位置合わせ"], Annotate, "Justify text", "select _ L|C|R|TL|TC|…", reshape::justify_text),
    c("TXT2MTXT", &["文字を結合"], Annotate, "Combine text", "select _", reshape::text_to_mtext),
    c("TCASE", &["大文字小文字変更"], Annotate, "Change text case", "select _ U|L|S|T|O", reshape::text_case),
    c("TCOUNT", &["文字に連番"], Annotate, "Number texts", "select _ X|Y|S first step O|P|S|F \"find\" (overwrite, prefix, suffix, replace)", reshape::number_texts),
    c("TORIENT", &["文字の向き"], Annotate, "Rotate text", "select _ angle|M (M: readable)", reshape::rotate_text),
    c("TEXTFIT", &["文字幅合わせ"], Annotate, "Fit text", "pick width", reshape::fit_text),
    c("ROOMTAG", &["部屋名", "室名"], Annotate, "Room name and area", "inside_point \"name\"", shapes::room_tag),
    c("DIM", &["寸法", "自動寸法", "寸法記入"], Annotate, "Dimension", "p1 p2 position | #line position | #line #line position | #circle [R|D] position …", annotate::dim),
    c("DIMLINEAR", &["DLI", "長さ寸法", "長さ寸法記入"], Annotate, "Linear dimension", "p1 p2 [T \"text\"] [H|V|R angle] position", annotate::dim_linear),
    c("DIMALIGNED", &["DAL", "平行寸法", "平行寸法記入"], Annotate, "Aligned dimension", "p1 p2 [T \"text\"] position", annotate::dim_aligned),
    c("DIMCONTINUE", &["DCO", "直列寸法", "直列寸法記入"], Annotate, "Continue dimension", "point …", annotate::dim_continue),
    c("DIMRADIUS", &["DRA", "半径寸法", "半径寸法記入"], Annotate, "Radius dimension", "pick [T \"text\"] position", annotate::dim_radius),
    c("DIMDIAMETER", &["DDI", "直径寸法", "直径寸法記入"], Annotate, "Diameter dimension", "pick [T \"text\"] position", annotate::dim_diameter),
    c("DIMANGULAR", &["DAN", "角度寸法", "角度寸法記入"], Annotate, "Angular dimension", "pick_line pick_line position", annotate::dim_angular),
    c("DIMBASELINE", &["DBA", "並列寸法", "並列寸法記入"], Annotate, "Baseline dimension", "point … (from the first point of the last one) | S pick", notes::dim_baseline),
    c("DIMORDINATE", &["DOR", "座標寸法", "座標寸法記入"], Annotate, "Ordinate dimension", "[O origin] point [X|Y] leader_end", notes::dim_ordinate),
    c("DIMARC", &["DAR", "弧長寸法", "弧長寸法記入"], Annotate, "Arc length dimension", "pick [T \"text\"] position", notes::dim_arc),
    c("QDIM", &["クイック寸法", "クイック寸法記入"], Annotate, "Quick dimension", "select _ [C|B|O|R|D] position (continuous, baseline, ordinate, radius, diameter)", notes::quick_dim),
    c("DIMSPACE", &["寸法線間隔"], Annotate, "Dimension space", "pick_base select _ spacing|A", notes::dim_space),
    c("DIMEDIT", &["DED", "寸法編集"], Annotate, "Edit dimension text", "N \"text\" select _ (<> is the value, alone it takes the own text back)", notes::dim_edit),
    c("DIMTEDIT", &["DIMTED", "寸法値位置変更"], Annotate, "Move dimension", "pick position", notes::dim_move),
    c("CENTERMARK", &["中心マーク"], Annotate, "Center mark", "pick …", notes::center_mark),
    c("CENTERLINE", &["中心線"], Annotate, "Centerline", "pick_line pick_line", notes::center_line_between),
    c("TOLERANCE", &["TOL", "幾何公差"], Annotate, "Tolerance", "POS|FLAT|PERP|PAR|… value [datum] point", notes::tolerance),
    c("LEADER", &["LE", "引出線", "引出線記入"], Annotate, "Leader", "tip point … _ \"text\"", annotate::leader),
    c("TABLE", &["TB", "表"], Annotate, "Table", "[H row_height] [W width,width,…] upper_left_corner \"cell|cell\" \"cell|cell\" … _ (one per row, heading first)", annotate::table),
    c("FRAME", &["図枠"], Annotate, "Sheet frame", "\"title\" \"number\" \"author\"", annotate::frame),

    c("LAYER", &["LA", "レイヤ", "レイヤー", "画層", "画層管理"], Layer, "Layer properties", "M name (make, use) | N name,name (make) | S name | C color names | LT linetype names | LW weight names | ON|OFF|F|T|LO|U|DEL names | R old new", manage::layer),
    c("ISOLATEOBJECTS", &["ISOLATE", "オブジェクト選択表示", "選択表示"], Layer, "Isolate objects", "select _", select::isolate_objects),
    c("HIDEOBJECTS", &["オブジェクト非表示"], Layer, "Hide objects", "select _", select::hide_objects),
    c("UNISOLATEOBJECTS", &["UNISOLATE", "UNHIDE", "オブジェクト選択表示終了", "選択表示終了"], Layer, "End object isolation", "", select::show_objects),
    c("LAYISO", &["レイヤー分離", "画層選択表示"], Layer, "Isolate layers", "select _", select::isolate),
    c("LAYUNISO", &["レイヤー分離解除", "画層選択表示解除"], Layer, "Unisolate layers", "", select::unisolate),
    c("LAYOFF", &["レイヤー非表示", "画層非表示"], Layer, "Turn off layers of objects", "select _", select::hide),
    c("LAYFRZ", &["画層フリーズ"], Layer, "Freeze layers of objects", "select _", select::freeze),
    c("LAYLCK", &["レイヤーロック", "LAYLOCK", "画層ロック"], Layer, "Lock layers of objects", "select _", select::lock),
    c("LAYULK", &["レイヤーロック解除", "LAYUNLOCK", "画層ロック解除"], Layer, "Unlock the layer of an object", "pick", select::unlock),
    c("LAYMCUR", &["現在層にする", "現在画層を変更"], Layer, "Make object's layer current", "pick", select::make_current),
    c("LAYON", &["全画層表示"], Layer, "Turn all layers on", "", organize::all_on),
    c("LAYTHW", &["全画層フリーズ解除"], Layer, "Thaw all layers", "", organize::thaw_all),
    c("LAYMCH", &["指定画層に移動"], Layer, "Match layer", "select _ pick|N name", organize::match_layer),
    c("LAYCUR", &["現在画層に移動"], Layer, "Change to current layer", "select _", organize::to_current_layer),
    c("COPYTOLAYER", &["指定画層に複写"], Layer, "Copy to layer", "select _ pick|N name _|base target", organize::copy_to_layer),
    c("LAYMRG", &["画層合成"], Layer, "Merge layers", "select _ pick|N name (their layers into that one)", organize::merge_layers),
    c("LAYDEL", &["画層削除"], Layer, "Delete layer with objects", "pick|N name,name Y", organize::delete_layers),
    c("LAYERP", &["画層復元"], Layer, "Previous layer settings", "", organize::previous_layers),
    c("LAYERSTATE", &["LAS", "画層状態管理"], Layer, "Layer states", "S|R|D name (save, restore, delete)", organize::layer_state),
    c("GROUP", &["G", "グループ", "オブジェクトグループ設定"], Layer, "Group", "select _", organize::group),
    c("UNGROUP", &["グループ解除"], Layer, "Ungroup", "select _", organize::ungroup),
    c("COLOR", &["COL", "色", "色設定"], Layer, "Current color", "color", manage::color),
    c("LINETYPE", &["LT", "線種", "線種設定"], Layer, "Current linetype", "name", manage::linetype),
    c("LWEIGHT", &["LW", "線幅", "線の太さ"], Layer, "Current lineweight", "millimetres | BYLAYER", manage::lweight),
    c("BLOCK", &["B", "ブロック", "図形登録", "ブロック登録"], Layer, "Create block", "name base select _", manage::block),
    c("INSERT", &["I", "ブロック挿入", "図形"], Layer, "Insert block", "name point x_scale y_scale angle | name S scale point angle", manage::insert),
    c("ATTDEF", &["ATT", "属性定義"], Layer, "Define attribute", "\"TAG\" \"default\" [J TL|MC|…] point height angle; then BLOCK it, TEXTEDIT sets the values", organize::attribute),
    c("BLOCKREPLACE", &["ブロック置換"], Layer, "Replace block", "old new | * select _ new (only these)", organize::replace_block),
    c("RENAME", &["REN", "名前変更"], Layer, "Rename", "B|LA|S old new", organize::rename),
    c("WBLOCK", &["ブロック書き出し"], Layer, "Write block…", "\"path\" B name | \"path\" O base select _", organize::write_block),
    c("XATTACH", &["XA", "XREF", "XR", "外部参照アタッチ"], Layer, "Attach external reference…", "\"path\" point scale", organize::attach),
    c("IMAGEATTACH", &["IAT", "IMAGE", "イメージアタッチ"], Layer, "Attach image…", "\"path\" lower_left width (mm)", organize::attach_image),
    c("PURGE", &["PU", "名前削除"], Layer, "Purge", "", manage::purge),
    c("DWGSCALE", &["図面縮尺", "縮尺", "図面尺度"], Layer, "Drawing scale", "denominator", manage::drawing_scale),
    c("PAPER", &["用紙", "用紙サイズ"], Layer, "Paper size", "A0…A4 | width,height", manage::paper),
    c("LAYOUT", &["LO", "レイアウト"], Layer, "Layout", "N name (make) | S name|Model (go there) | C old new | D name | R old new | ?", layout::layout),
    c("MODEL", &["モデル"], Layer, "Model", "back from a layout", layout::model),
    c("MVIEW", &["MV", "ビューポート", "浮動ビューポート管理"], Layer, "Viewport", "on a layout: [S scale] corner corner | [S scale] F (fit) | NE model_corner model_corner [S scale] lower_left | ON|OFF select _", layout::mview),
    c("VPLAYER", &["ビューポート画層管理"], Layer, "Layers in viewports", "F|T layers select _ (freeze in viewports)", layout::vplayer),
    c("LTSCALE", &["LTS", "線種尺度"], Layer, "Linetype scale", "factor", manage::ltscale),
    c("INSUNITS", &["挿入単位"], Layer, "Unit of the drawing", "1 inches|2 feet|4 mm|5 cm|6 m (the numbers in its DXF stay and mean this unit: from mm to m everything is 1000 times as large)", manage::units),
    c("TEXTSIZE", &["文字サイズ"], Layer, "Text height", "paper_mm", manage::text_size),
    c("PENWIDTH", &["線色の太さ"], Layer, "Lineweight of a color", "color_number mm", manage::pen_width),
    c("DIMSTYLE", &["寸法設定", "DIMSET", "D", "DST", "寸法スタイル", "寸法スタイル管理"], Layer, "Dimension style", "T text_mm | A arrow_mm | S F|D|T|N | P decimals | C Y|N … | AP select _ (existing ones take the style)", manage::dimset),

    c("SYMBOL", &["SY", "記号", "シンボル"], Schematic, "Symbol", "id [T \"tag\"] [V \"value\"] [R angle] [S scale] point …", schematic::symbol),
    c("CIRCUIT", &["CKT", "回路", "展開接続図"], Schematic, "Circuit from text", "upper_left width_mm first_number \"rung\" …; rung: ID:TAG in series, (… | …) in parallel, load last", schematic::from_text),
    c("WIRE", &["W", "配線", "電線"], Schematic, "Wire", "point point … (D = direct, O = right angles)", schematic::wire),
    c("LADDER", &["LAD", "ラダー", "ラダー図"], Schematic, "Ladder frame", "corner width_mm pitch_mm rungs first_number", schematic::ladder),
    c("PIPE", &["PI", "配管"], Schematic, "Pipe", "[S size] [M S|D] point point …", schematic::pipe),
    c("WIRENUM", &["WN", "線番"], Schematic, "Number wires", "first_number", schematic::wire_numbers),
    c("COILREF", &["接点参照", "クロスリファレンス"], Schematic, "Coil / contact references", "", schematic::cross_reference),
    c("PARTS", &["BOM", "部品表"], Schematic, "Parts list", "upper_left_corner (166 mm wide, 7 mm a row)", schematic::parts),

    c("NEW", &["新規", "新規作成"], File, "New", "", manage::new),
    c("OPEN", &["開く"], File, "Open…", "\"path\"", manage::open),
    c("SAVE", &["QSAVE", "保存", "上書き保存"], File, "Save", "", manage::save),
    c("SAVEAS", &["名前を付けて保存"], File, "Save as…", "", manage::save_as),
    c("DWGHISTORY", &["図面履歴"], File, "Drawing history…", "", manage::history),
    c("PLOT", &["印刷", "PRINT"], File, "Plot…", "", manage::print),
    c("PLOTWINDOW", &["印刷範囲", "PRINTWINDOW"], File, "Plot a window…", "corner corner", manage::print_window),
    c("EXPORT", &["EXP", "書き出し"], File, "Export (PDF, SVG, PNG)…", "\"path\"", manage::export),
    c("CLOSE", &["閉じる"], File, "Close", "", manage::close),
    c("QUIT", &["EXIT", "終了"], File, "Quit", "", manage::quit),

    c("UNDO", &["U", "元に戻す"], Edit, "Undo", "", nothing),
    c("REDO", &["やり直し"], Edit, "Redo", "", nothing),
    c("TAKEBACK", &["AI変更取り消し"], Edit, "Take back a change by AI", "", manage::take_back),
    c("AGAIN", &[".", "もう一度"], Edit, "Repeat with the same answers", "[select _ | point | pick …], as the last change asks for", crate::again::again),
    c("COPYCLIP", &["クリップボードにコピー"], Edit, "Copy to clipboard", "select _", manage::copy_clip),
    c("CUTCLIP", &["クリップボードに切り取り"], Edit, "Cut", "select _", manage::cut_clip),
    c("PASTECLIP", &["貼り付け"], Edit, "Paste", "point | O", manage::paste_clip),
    c("COPYBASE", &["基点コピー"], Edit, "Copy with base point", "base select _", manage::copy_base),
    c("CUTBASE", &["基点切り取り"], Edit, "Cut with base point", "base select _", manage::cut_base),
    c("PASTEORIG", &["同一位置に貼り付け"], Edit, "Paste to original coordinates", "", manage::paste_original),
    c("PASTEBLOCK", &["ブロック貼り付け"], Edit, "Paste as block", "point", manage::paste_block),
    c("SELECTALL", &["AI_SELALL", "すべて選択"], Edit, "Select all", "", select::all),
    c("SELECT", &["選択", "オブジェクト選択"], Edit, "Select", "select _", select::select),
    c("SELECTSIMILAR", &["SIM", "類似選択", "類似オブジェクト選択"], Edit, "Select similar", "select _", select::similar),
    c("SELECTINVERT", &["INV", "選択の反転"], Edit, "Invert the selection", "select _", select::invert),
    c("QSELECT", &["QS", "条件選択", "属性選択", "クイック選択"], Edit, "Quick select…", "[K type,type] [LA layer] [C color] [LT linetype] [W weight] [H height] [B block] …", select::quick),
    c("FIND", &["REPLACE", "検索", "文字検索", "置換"], Edit, "Find and replace…", "\"text\" [\"replacement\"]", select::find_text),
    c("OPTIONS", &["OP", "PREFERENCES", "設定", "オプション"], Edit, "Options…", "", manage::options),
    c("THEME", &["テーマ"], View, "Theme", "D|L", manage::theme),
    c("LANG", &["LANGUAGE", "言語"], View, "Language", "en | ja", manage::language),
    c("ZOOM", &["Z", "ズーム"], View, "Zoom", "E | P | factor | corner corner", manage::zoom),
    c("VIEW", &["V", "ビュー管理"], View, "Named views", "W name corner corner | R name | D name", organize::view),
    c("CLEANSCREENON", &["フルスクリーン表示"], View, "Clean screen", "", manage::clean_on),
    c("CLEANSCREENOFF", &["フルスクリーン表示終了"], View, "End clean screen", "", manage::clean_off),
    c("PROPERTIES", &["PR", "MO", "PROPS", "オブジェクトプロパティ管理"], View, "Properties and layers", "", manage::properties),
    c("PROFILE", &["PROFILER", "プロファイラ"], View, "Profiler", "", manage::profile),
    c("PAN", &["P", "画面移動"], View, "Pan", "from to", manage::pan),

    c("DIST", &["DI", "距離", "測定", "距離計算"], Inquiry, "Measure distance", "p1 p2", manage::dist),
    c("AREA", &["AA", "面積", "面積計算"], Inquiry, "Measure area", "inside_point | point point point … | O pick", manage::area),
    c("MEASUREGEOM", &["MEA", "ジオメトリ計測"], Inquiry, "Measure", "D p1 p2 | R pick | A vertex p1 p2 | AR inside_point", organize::measure),
    c("MASSPROP", &["マスプロパティ"], Inquiry, "Mass properties", "select _", organize::mass),
    c("COUNT", &["個数", "ブロック数"], Inquiry, "Count blocks", "_ | select _", organize::count),
    c("CHECK", &["検査", "図面検査"], Inquiry, "Check the drawing", "", manage::check),
    c("COMPARE", &["図面比較"], Inquiry, "Compare drawings…", "\"older file\"", organize::compare),
    c("ID", &["座標", "位置表示"], Inquiry, "ID point", "point", manage::id),
    c("CURSOR", &["カーソル"], Inquiry, "Cursor for AI", "point | H heading | T turn | OFF …; then ^ahead,left ^100 ^F ^L ^B ^R are points, ^ as an angle its heading", manage::cursor),
    c("LIST", &["LI", "LS", "情報", "オブジェクト情報"], Inquiry, "List", "select _", manage::list),
];
