use shaku_engine::*;

#[test]
fn works_in_japanese() {
    assert!(i18n::set_lang("ja-JP"));
    let mut s = Session::default();
    s.submit("線分");
    assert_eq!(s.prompt(), "1点目を指定");
    s.submit("０，０");
    s.submit("１０、０");
    s.enter();
    assert_eq!(s.doc.len(), 1);
    // Options answer to their Japanese labels as well.
    s.script("円 0,0 直径 50").unwrap();
    assert_eq!(s.doc.len(), 2);
    // Commands have the names of the Japanese AutoCAD, and the ones Shaku had before.
    for (word, name) in [
        ("ポリゴン", "POLYGON"), ("多角形", "POLYGON"), ("マルチライン", "MLINE"), ("二重線", "MLINE"), ("文字記入", "TEXT"), ("マルチテキスト", "MTEXT"),
        ("配列複写", "ARRAY"), ("位置合わせ", "ALIGN"), ("重複オブジェクト削除", "OVERKILL"), ("ディバイダ", "DIVIDE"), ("メジャー", "MEASURE"), ("表", "TABLE"), ("表示順序", "DRAWORDER"), ("オブジェクト選択表示", "ISOLATEOBJECTS"), ("オブジェクト非表示", "HIDEOBJECTS"), ("オブジェクト選択表示終了", "UNISOLATEOBJECTS"), ("画層", "LAYER"), ("レイヤー", "LAYER"), ("画層選択表示", "LAYISO"), ("長さ寸法記入", "DIMLINEAR"), ("寸法スタイル管理", "DIMSTYLE"),
        ("ブロック登録", "BLOCK"), ("名前削除", "PURGE"), ("クイック選択", "QSELECT"), ("オプション", "OPTIONS"), ("図面履歴", "DWGHISTORY"), ("図面比較", "COMPARE"), ("レイアウト", "LAYOUT"), ("モデル", "MODEL"), ("浮動ビューポート管理", "MVIEW"), ("ビューポート画層管理", "VPLAYER"), ("印刷", "PLOT"),
        ("構築線", "XLINE"), ("ドーナツ", "DONUT"), ("雲マーク", "REVCLOUD"), ("境界作成", "BOUNDARY"), ("長さ変更", "LENGTHEN"), ("ポリライン編集", "PEDIT"), ("並列寸法記入", "DIMBASELINE"), ("弧長寸法記入", "DIMARC"), ("画層合成", "LAYMRG"), ("グループ", "GROUP"), ("属性定義", "ATTDEF"), ("外部参照アタッチ", "XATTACH"), ("イメージアタッチ", "IMAGEATTACH"),
    ] {
        assert_eq!(cmd::find(word).map(|c| c.name), Some(name), "{word}");
    }
    // Typed in the window, too, where a long vowel is no minus.
    let mut w = Session::default();
    w.submit("ドーナツ");
    assert_eq!(w.command().map(|c| c.name), Some("DONUT"));
    // Without switching to Japanese input: how the names are read.
    for (typed, name) in [
        ("ido", "MOVE"), ("torimu", "TRIM"), ("en", "CIRCLE"), ("sunpou", "DIM"), ("hattin", "HATCH"), ("hacchi", "HATCH"), ("gasou", "LAYER"), ("いどう", "MOVE"), ("トリ", "TRIM"),
        ("fukusya", "COPY"), ("fukusha", "COPY"), ("gousei", "LAYMRG"), ("kensa", "CHECK"), ("l", "LINE"), ("lmc", "LAYMCUR"),
    ] {
        assert_eq!(search::search(typed, &[]).first().map(|c| c.name), Some(name), "{typed}");
    }
    s.script("LAYOUT N _\nLAYOUT S レイアウト1\nLAYOUT S モデル").unwrap();
    assert_eq!((s.doc.space(), s.doc.tables().layouts[0].name.as_str()), (0, "レイアウト1"));
    assert!(i18n::set_lang("English") && !i18n::set_lang("xx"));
}
