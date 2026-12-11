use gedcom::quality::{self, Category};
use gedcom::*;

const FILE: &str = "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Jean /MARTIN/
1 SEX M
1 SEX M
1 BIRT
2 DATE 31 FEB 1900
1 DEAT
1 RESI
2 PLAC Lyon
2 NOTE
1 FOO bar
1 FAMS @F1@
1 FAMC @F2@
1 ASSO @I3@
2 ROLE WITN
0 @I2@ INDI
1 NAME Marie /DURAND/
1 SEX X
1 FAMS @F1@
0 @I3@ INDI
1 NAME Paul /TÉMOIN/
0 @I4@ INDI
1 NAME Seul /ISOLÉ/
1 SOUR @I2@
0 @F1@ FAM
1 HUSB @I1@
0 @F2@ FAM
0 @F3@ FAM
0 @N1@ SNOTE
0 @N2@ SNOTE Texte jamais cité
0 @R1@ REPO
1 NAME Archives
0 TRLR
";

fn codes(issues: &[gedcom::analysis::check::Issue]) -> Vec<&'static str> {
    issues.iter().filter(|i| !i.ignored).map(|i| i.code).collect()
}

#[test]
fn detects_structure_empty_and_unused() {
    let g = Gedcom::parse(FILE).unwrap();
    let issues = quality::run(&g);
    let c = codes(&issues);
    for code in [
        "too_many",
        "invalid_value",
        "tag_not_allowed",
        "wrong_pointer",
        "empty_fact",
        "empty_note",
        "empty_family",
        "unused_record",
        "missing_backlink",
        "disconnected",
    ] {
        assert!(c.contains(&code), "{code} absent de {c:?}");
    }
    // The witness (ASSO) is connected to the root individual, not the isolated individual.
    let disc: Vec<&str> = issues.iter().filter(|i| i.code == "disconnected").map(|i| i.xref.as_str()).collect();
    assert_eq!(disc, ["I4"]);
    // Family F2 is empty (F1 has one member); each is reported at most once.
    let empty: Vec<&str> = issues.iter().filter(|i| i.code == "empty_family").map(|i| i.xref.as_str()).collect();
    assert_eq!(empty, ["F2", "F3"]);
    // The repository without a citation is unused, the empty note is only reported once.
    assert_eq!(issues.iter().filter(|i| i.xref == "N1").count(), 1);
    assert!(issues.iter().any(|i| i.code == "unused_record" && i.xref == "N2"));
    // Categories.
    assert_eq!(quality::category("empty_note"), Category::Empty);
    assert_eq!(quality::category("too_many"), Category::Structure);
}

#[test]
fn batch_fixes_keep_other_structures() {
    let mut g = Gedcom::parse(FILE).unwrap();
    let issues = quality::run(&g);
    let fixable: Vec<_> = issues
        .iter()
        .filter(|i| matches!(i.code, "empty_fact" | "empty_note" | "empty_family" | "missing_backlink"))
        .cloned()
        .collect();
    let n = g.fix_issues(&fixable);
    assert_eq!(n, fixable.len());
    let i1 = g.get("I1").unwrap();
    assert!(i1.child("DEAT").is_none(), "événement vide retiré");
    assert!(i1.child("RESI").is_some_and(|r| r.child("NOTE").is_none()), "note vide retirée, résidence gardée");
    assert!(i1.child("BIRT").is_some());
    assert!(g.get("F2").is_none() && g.get("F3").is_none() && g.get("N1").is_none());
    // I1 is cited in F2 (FAMC): the family was deleted, so the link too.
    assert!(g.get("I1").unwrap().child("FAMC").is_none());
    // I2 claims to be a member of F1 without being in it: restored as WIFE.
    assert!(g.get("F1").unwrap().children_with("WIFE").any(|n| n.pointer() == Some("I2")));
    let after = codes(&quality::run(&g));
    for code in ["empty_fact", "empty_note", "empty_family", "missing_backlink"] {
        assert!(!after.contains(&code), "{code} encore présent : {after:?}");
    }
}

#[test]
fn ignore_and_unignore() {
    let mut g = Gedcom::parse(FILE).unwrap();
    assert!(g.ignore_issue("I4", "disconnected"));
    let i = quality::run(&g).into_iter().find(|i| i.code == "disconnected").unwrap();
    assert!(i.ignored);
    assert!(g.unignore_issue("I4", "disconnected"));
    assert!(!quality::run(&g).into_iter().find(|i| i.code == "disconnected").unwrap().ignored);
}

#[test]
fn broken_link_removed() {
    let mut g =
        Gedcom::parse("0 HEAD\n1 GEDC\n2 VERS 7.0\n0 @I1@ INDI\n1 FAMC @F9@\n1 BIRT\n2 SOUR @S9@\n0 TRLR\n").unwrap();
    let issues: Vec<_> = quality::run(&g).into_iter().filter(|i| i.code == "broken_link").collect();
    assert_eq!(issues.len(), 2);
    assert_eq!(g.fix_issues(&issues), 2);
    let i1 = g.get("I1").unwrap();
    assert!(i1.child("FAMC").is_none() && i1.child("BIRT").unwrap().child("SOUR").is_none());
}

#[test]
fn gedcom_551_skips_schema() {
    let g = Gedcom::parse("0 HEAD\n1 GEDC\n2 VERS 5.5.1\n0 @I1@ INDI\n1 FOO x\n0 TRLR\n").unwrap();
    assert!(!codes(&quality::run(&g)).contains(&"tag_not_allowed"));
}

#[test]
fn citation_checks_have_categories() {
    assert_eq!(quality::category("role_sex_mismatch"), Category::Family);
    assert_eq!(quality::category("outside_source_period"), Category::Dates);
}

const MEDIA: &str = "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Jean /MARTIN/
1 OBJE @M1@
1 OBJE @M2@
1 OBJE @M3@
0 @M1@ OBJE
1 FILE Actes/naissance.jpg
2 FORM image/jpeg
0 @M2@ OBJE
1 FILE Actes/naissance.jpg
2 FORM image/jpeg
1 NOTE Copie
0 @M3@ OBJE
1 FILE Vieux/deces.jpg
0 @M4@ OBJE
1 FILE Perdu.pdf
2 FORM application/pdf
0 @M5@ OBJE
1 FILE https://example.org/acte
2 FORM text/html
0 TRLR
";

fn media_issues(g: &Gedcom) -> Vec<gedcom::analysis::check::Issue> {
    let folder =
        vec!["Actes/naissance.jpg".to_string(), "Actes/deces.jpg".to_string(), "Portraits/jean.png".to_string()];
    let exists = |f: &str| folder.iter().any(|x| x == f);
    quality::run_with(g, Some(&quality::Files { exists: &exists, folder: &folder }))
}

#[test]
fn media_checks() {
    let g = Gedcom::parse(MEDIA).unwrap();
    let issues = media_issues(&g);
    let codes = |code: &str| issues.iter().filter(|i| i.code == code).map(|i| i.xref.as_str()).collect::<Vec<_>>();
    assert_eq!(codes("duplicate_media"), ["M2"]);
    assert_eq!(codes("moved_file"), ["M3"]);
    assert_eq!(codes("missing_file"), ["M4"]);
    assert_eq!(codes("missing_form"), ["M3"]);
    assert!(issues.iter().all(|i| i.code != "missing_required"));
    let files: Vec<&str> =
        issues.iter().filter(|i| i.code == "unattached_file").map(|i| i.related[0].as_str()).collect();
    assert_eq!(files, ["Portraits/jean.png"]);
    assert!(
        issues.iter().filter(|i| i.code == "unattached_file").all(|i| quality::category(i.code) == Category::Files)
    );
    // Without access to the files: only what can be seen in the .ged.
    let plain = quality::run(&g);
    assert!(plain.iter().all(|i| !matches!(i.code, "moved_file" | "missing_file" | "unattached_file")));
}

#[test]
fn media_fixes() {
    let mut g = Gedcom::parse(MEDIA).unwrap();
    let issues = media_issues(&g);
    let fixable: Vec<_> = issues
        .iter()
        .filter(|i| quality::category(i.code) == Category::Media || i.code == "unattached_file")
        .cloned()
        .collect();
    assert_eq!(g.fix_issues(&fixable), 4);
    // Duplicate merged: a single link, the note kept.
    assert!(g.get("M2").is_none());
    let indi = g.get("I1").unwrap();
    assert_eq!(indi.children_with("OBJE").filter(|o| o.val() == "@M1@").count(), 1);
    assert!(g.get("M1").unwrap().child("NOTE").is_some());
    // Path fixed, format inferred.
    let f = g.get("M3").unwrap().child("FILE").unwrap();
    assert_eq!(f.val(), "Actes/deces.jpg");
    assert_eq!(f.child_val("FORM"), Some("image/jpeg"));
    // Media created for the folder's files.
    assert!(g.media_by_file("Portraits/jean.png").is_some());
    assert!(media_issues(&g).iter().all(|i| i.code == "missing_file" || quality::category(i.code) != Category::Media));
}

const PLACES: &str = "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 BIRT
2 PLAC Saint-Étienne, Loire, Auvergne-Rhône-Alpes, France
3 MAP
4 LATI N45.43
4 LONG E4.39
1 DEAT
2 PLAC St Etienne, Loire, Auvergne-Rhône-Alpes, France
1 RESI
2 PLAC Saint-Étienne, Loire, Auvergne-Rhône-Alpes, France
1 BURI
2 PLAC Unias, Loire, Rhône-Alpes, France
1 CHR
2 PLAC Unias
1 EVEN
2 PLAC Saint-Martin
1 OCCU
2 PLAC Saint-Martin, Isère, Auvergne-Rhône-Alpes, France
1 EDUC
2 PLAC Saint-Martin, Gard, Occitanie, France
1 GRAD
2 PLAC Lyon, Rhône, Auvergne-Rhône-Alpes, France
3 MAP
4 LATI quarante-cinq
4 LONG E4.83
0 TRLR
";

#[test]
fn place_checks() {
    let g = Gedcom::parse(PLACES).unwrap();
    let issues = quality::run(&g);
    let of = |code: &str| issues.iter().filter(|i| i.code == code).map(|i| i.related.clone()).collect::<Vec<_>>();
    // Variants: different spelling, and abbreviated form of a single place; “Saint-Martin” is
    // ambiguous.
    let variants = of("possible_duplicate_place");
    assert!(variants.contains(&vec![
        "St Etienne, Loire, Auvergne-Rhône-Alpes, France".to_string(),
        "Saint-Étienne, Loire, Auvergne-Rhône-Alpes, France".to_string()
    ]));
    assert!(variants.contains(&vec!["Unias".to_string(), "Unias, Loire, Rhône-Alpes, France".to_string()]));
    assert_eq!(variants.len(), 2);
    assert_eq!(
        of("place_hierarchy"),
        [vec!["Loire".to_string(), "Rhône-Alpes".to_string(), "Auvergne-Rhône-Alpes".to_string()]]
    );
    assert_eq!(of("bad_coords"), [vec!["Lyon, Rhône, Auvergne-Rhône-Alpes, France".to_string()]]);
    assert!(of("missing_coords").contains(&vec!["Saint-Martin".to_string()]));
    assert!(
        issues.iter().filter(|i| i.code == "missing_coords").all(|i| quality::category(i.code) == Category::Coords)
    );
}

#[test]
fn place_fixes() {
    let mut g = Gedcom::parse(PLACES).unwrap();
    // Duplicate places are compared in the merge window, never fixed in bulk.
    let fix: Vec<_> = quality::run(&g)
        .into_iter()
        .filter(|i| matches!(i.code, "possible_duplicate_place" | "place_hierarchy"))
        .collect();
    assert_eq!(g.fix_issues(&fix), 1);
    let names: Vec<String> = g.places().into_iter().map(|p| p.name).collect();
    assert!(!names.iter().any(|n| n.contains(", Rhône-Alpes")));
}

#[test]
fn repeated_vital_events_merge_or_conflict() {
    let g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BIRT
2 DATE ABT 1819
2 SOUR @S1@
1 BAPM
2 DATE 19 MAY 1819
2 PLAC Wien
1 BIRT
2 DATE 12 MAR 1819
2 PLAC Wien
2 SOUR @S2@
1 BAPM
2 DATE 19 AUG 1819
1 DEAT
2 DATE 1960
1 DEAT
2 DATE 1962
1 CHR
2 DATE EST 1747
1 CHR
2 DATE ABT 1754
1 BURI
2 TYPE civil
2 DATE 1962
1 BURI
2 TYPE religious
2 DATE 1962
0 @S1@ SOUR
1 TITL A
0 @S2@ SOUR
1 TITL B
0 TRLR
",
    )
    .unwrap();
    let issues = quality::run(&g);
    let mut found: Vec<(&str, Vec<usize>)> = issues
        .iter()
        .filter(|i| matches!(i.code, "duplicate_fact" | "conflicting_fact"))
        .map(|i| (i.code, i.path.clone()))
        .collect();
    found.sort();
    // The second birth is within the first; the second baptism and death contradict theirs; two
    // estimates that only overlap are two readings, not one event; the burials have different types.
    assert_eq!(
        found,
        [
            ("conflicting_fact", vec![4]),
            ("conflicting_fact", vec![6]),
            ("conflicting_fact", vec![8]),
            ("duplicate_fact", vec![3])
        ]
    );
    assert_eq!(quality::category("duplicate_fact"), Category::Duplicates);
    assert_eq!(quality::category("conflicting_fact"), Category::Dates);

    let mut g = g;
    let dup: Vec<_> = issues.into_iter().filter(|i| i.code == "duplicate_fact").collect();
    assert_eq!(g.fix_issues(&dup), 1);
    let births: Vec<&Node> = g.get("I1").unwrap().children_with("BIRT").collect();
    assert_eq!(births.len(), 1);
    assert_eq!(births[0].child_val("DATE"), Some("12 MAR 1819"));
    assert_eq!(births[0].child_val("PLAC"), Some("Wien"));
    assert_eq!(births[0].children_with("SOUR").count(), 2);
}

#[test]
fn an_estimate_beside_an_exact_baptism_or_burial_goes() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BIRT
2 DATE ABT 1819
2 SOUR @S1@
1 BAPM
2 DATE 19 MAY 1819
2 PLAC Wien
1 DEAT
2 DATE BEF 1772
1 BURI
2 DATE 21 AUG 1766
0 @I2@ INDI
1 NAME Kept /HOFER/
1 BIRT
2 DATE AFT 1830
1 BAPM
2 DATE 19 MAY 1819
1 DEAT
2 DATE ABT 1900
2 AGE 80y
1 BURI
2 DATE 3 MAR 1900
0 @I3@ INDI
1 NAME Elsewhere /HOFER/
1 BIRT
2 DATE ABT 1819
2 PLAC Linz
1 CHR
2 DATE 19 MAY 1819
2 PLAC Wien
1 DEAT
2 DATE ABT 1900
1 BURI
2 DATE 1900
0 @S1@ SOUR
1 TITL A
0 TRLR
",
    )
    .unwrap();
    let issues: Vec<_> = quality::run(&g).into_iter().filter(|i| i.code == "superseded_estimate").collect();
    // A birth after the baptism, an estimate with an age, another place or a burial known only to
    // the year are kept.
    let found: Vec<(&str, Vec<usize>)> = issues.iter().map(|i| (i.xref.as_str(), i.path.clone())).collect();
    assert_eq!(found, [("I1", vec![1]), ("I1", vec![3])]);
    assert_eq!(quality::category("superseded_estimate"), Category::Duplicates);

    assert_eq!(g.fix_issues(&issues), 2);
    let r = g.get("I1").unwrap();
    assert!(r.child("BIRT").is_none() && r.child("DEAT").is_none());
    assert_eq!(r.child("BAPM").unwrap().child("SOUR").and_then(|s| s.pointer()), Some("S1"));
}

#[test]
fn an_age_far_from_the_dates_is_reported() {
    let g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BAPM
2 DATE 19 MAY 1819
1 DEAT
2 DATE 3 MAR 1909
2 AGE 90d
1 BURI
2 DATE 5 MAR 1909
2 AGE 91y
1 FAMS @F1@
0 @I2@ INDI
1 NAME Josef /BAUER/
1 BIRT
2 DATE 1815
1 FAMS @F1@
0 @F1@ FAM
1 HUSB @I2@
1 WIFE @I1@
1 MARR
2 DATE 12 JUN 1845
2 HUSB
3 AGE 24y
2 WIFE
3 AGE 26y
0 TRLR
",
    )
    .unwrap();
    let mut found: Vec<(&str, String, Vec<usize>)> = quality::run(&g)
        .into_iter()
        .filter(|i| matches!(i.code, "age_mismatch" | "age_read_as_days"))
        .map(|i| (i.code, i.xref, i.path))
        .collect();
    found.sort();
    // 90 days for a death at 89 years (years read as days); the burial's 91 is within 2 years; the
    // husband born in 1815 could be 29 or 30, not 24; the wife's 26 is right.
    assert_eq!(
        found,
        [("age_mismatch", "F1".to_string(), vec![2, 1]), ("age_read_as_days", "I1".to_string(), vec![2])]
    );
    assert_eq!(quality::category("age_mismatch"), Category::Dates);
}

#[test]
fn the_same_couple_in_two_families_is_merged() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Josef /BAUER/
1 FAMS @F1@
1 FAMS @F2@
1 FAMS @F3@
1 FAMS @F4@
0 @I2@ INDI
1 NAME Anna /HOFER/
1 FAMS @F1@
1 FAMS @F2@
1 FAMS @F5@
0 @I3@ INDI
1 NAME Maria /BAUER/
1 FAMC @F2@
1 FAMC @F3@
0 @I4@ INDI
1 NAME Other /WIFE/
1 FAMS @F4@
0 @I5@ INDI
1 NAME Lone /CHILD/
1 FAMC @F5@
0 @F1@ FAM
1 HUSB @I1@
1 WIFE @I2@
1 MARR
2 DATE 1845
0 @F2@ FAM
1 HUSB @I1@
1 WIFE @I2@
1 CHIL @I3@
1 RESI
2 PLAC Wien
0 @F3@ FAM
1 HUSB @I1@
1 CHIL @I3@
0 @F4@ FAM
1 HUSB @I1@
1 WIFE @I4@
0 @F5@ FAM
1 WIFE @I2@
1 CHIL @I5@
0 TRLR
",
    )
    .unwrap();
    let issues: Vec<_> = quality::run(&g).into_iter().filter(|i| i.code == "same_couple").collect();
    // F1, F2 (same spouses) and F3 (the husband alone, a child of F2) are one union, kept in F2
    // (a child and an event); another wife, or a mother alone with another child, are not.
    let mut found: Vec<(&str, &str)> = issues.iter().map(|i| (i.xref.as_str(), i.related[0].as_str())).collect();
    found.sort();
    assert_eq!(found, [("F1", "F2"), ("F3", "F2")]);
    assert_eq!(quality::category("same_couple"), Category::Duplicates);

    assert_eq!(g.fix_issues(&issues), 2);
    assert!(g.get("F1").is_none() && g.get("F3").is_none());
    let f = g.family("F2").unwrap();
    assert_eq!(f.children(), ["I3"]);
    assert_eq!(f.events().len(), 2);
    assert!(g.get("F4").is_some() && g.get("F5").is_some());
}

#[test]
fn copies_of_a_source_are_merged() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BIRT
2 SOUR @S1@
3 PAGE fol. 12
2 SOUR @S2@
3 PAGE fol. 12
1 DEAT
2 SOUR @S4@
3 PAGE p. 8
2 SOUR @S5@
3 PAGE p.8
0 @I2@ INDI
1 NAME Josef /BAUER/
1 BIRT
2 SOUR @S2@
3 PAGE fol. 30
2 SOUR @S3@
3 PAGE fol. 30
0 @S1@ SOUR
1 TITL Haunersdorf — Registres paroissiaux
1 PUBL Baptêmes 1735–1820
1 DATA
2 EVEN BAPM
3 DATE FROM 1731 TO 1731
1 REPO @R1@
0 @S2@ SOUR
1 TITL Haunersdorf — Registresparoissiaux
1 PUBL Baptêmes 1735-1820
1 DATA
2 EVEN BAPM
3 DATE FROM 1706 TO 1706
1 REPO @R1@
1 NOTE Read on the parish's microfilm
0 @S3@ SOUR
1 TITL Haunersdorf — Registres paroissiaux
1 PUBL Mariages 1735–1820
1 REPO @R1@
0 @S4@ SOUR
1 TITL Death of Vitus KRAUT
1 PUBL Sterbebuch 1800–1830
0 @S5@ SOUR
1 TITL Death of Vitus Kraut, Hanfthal
1 PUBL Sterbebuch 1800-1830
0 @R1@ REPO
1 NAME Archives
0 TRLR
",
    )
    .unwrap();
    let issues = quality::run(&g);
    let of = |code| -> Vec<(String, String)> {
        issues.iter().filter(|i| i.code == code).map(|i| (i.xref.clone(), i.related[0].clone())).collect()
    };
    // S1 and S2 are the same register (spaces and dashes aside), kept in S2, the more cited; S3 is
    // another register of the parish. S4 and S5 are one record cited twice by the same death.
    assert_eq!(of("duplicate_source"), [("S1".to_string(), "S2".to_string())]);
    assert_eq!(of("possible_duplicate_source"), [("S4".to_string(), "S5".to_string())]);
    assert_eq!(quality::category("duplicate_source"), Category::Duplicates);

    let copies: Vec<_> = issues.into_iter().filter(|i| i.code == "duplicate_source").collect();
    assert_eq!(g.fix_issues(&copies), 1);
    assert!(g.get("S1").is_none());
    let birth = g.get("I1").unwrap().child("BIRT").unwrap();
    assert_eq!(birth.children_with("SOUR").map(|s| s.val()).collect::<Vec<_>>(), ["@S2@"]);
    assert!(g.get("S2").unwrap().child("NOTE").is_some());
    // The period of the merged source covers both records.
    let data = g.get("S2").unwrap().child("DATA").unwrap();
    assert_eq!(data.children_with("EVEN").count(), 1);
    assert_eq!(data.path_val(&["EVEN", "DATE"]), Some("FROM 1706 TO 1731"));
}

#[test]
fn a_lead_whose_record_is_cited_is_closed() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BAPM
2 DATE 19 MAY 1819
2 SOUR @S1@
1 DEAT
2 DATE 1880
1 _GR_TASK BIRT
2 _GR_STAT PLANNED
1 _GR_TASK DEAT
2 _GR_STAT PLANNED
1 FAMS @F1@
0 @I2@ INDI
1 NAME Josef /BAUER/
1 BURI
2 SOUR @S1@
1 _GR_TASK DEAT
2 _GR_STAT NOT_FOUND
1 FAMS @F1@
0 @F1@ FAM
1 HUSB @I2@
1 WIFE @I1@
1 MARR
2 SOUR @S1@
1 _GR_TASK MARR
1 _GR_TASK MARR
2 _GR_STAT PLANNED
0 @S1@ SOUR
1 TITL Register
0 TRLR
",
    )
    .unwrap();
    let issues: Vec<_> = quality::run(&g).into_iter().filter(|i| i.code == "stale_lead").collect();
    // The baptism is cited, the marriage too (two logs of it, as a merge of two families leaves
    // them); the death has no citation; a lead searched in vain is left to the user.
    let mut found: Vec<(&str, Vec<usize>)> = issues.iter().map(|i| (i.xref.as_str(), i.path.clone())).collect();
    found.sort();
    assert_eq!(found, [("F1", vec![3]), ("F1", vec![4]), ("I1", vec![3])]);
    assert_eq!(quality::category("stale_lead"), Category::Research);

    assert_eq!(g.fix_issues(&issues), 3);
    assert!(quality::run(&g).iter().all(|i| i.code != "stale_lead"));
    use gedcom::leads::Goal;
    use gedcom::research_log::TaskState;
    assert_eq!(g.research_task("I1", Goal::Birth).unwrap().state, TaskState::Found);
    assert_eq!(g.research_task("F1", Goal::Marriage).unwrap().state, TaskState::Found);
    assert_eq!(g.research_task("I1", Goal::Death).unwrap().state, TaskState::Planned);
}

#[test]
fn saving_a_record_closes_the_leads_it_fills() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BIRT
2 SOUR @S1@
1 _GR_TASK BIRT
2 _GR_STAT PLANNED
0 @I2@ INDI
1 NAME Josef /BAUER/
1 BIRT
2 SOUR @S1@
1 _GR_TASK BIRT
2 _GR_STAT PLANNED
0 @S1@ SOUR
1 TITL Register
0 TRLR
",
    )
    .unwrap();
    assert_eq!(g.close_found_leads(&["I1".to_string()]), 1);
    use gedcom::leads::Goal;
    use gedcom::research_log::TaskState;
    assert_eq!(g.research_task("I1", Goal::Birth).unwrap().state, TaskState::Found);
    assert_eq!(g.research_task("I2", Goal::Birth).unwrap().state, TaskState::Planned);
}

#[test]
fn an_age_in_years_written_as_days_is_read_in_years() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BAPM
2 DATE 19 MAY 1819
1 DEAT
2 DATE 3 MAR 1909
2 AGE 89d
1 BURI
2 DATE 5 MAR 1909
2 AGE 6d
1 FAMS @F1@
0 @I2@ INDI
1 NAME Josef /BAUER/
1 BIRT
2 DATE 1 JAN 1815
1 FAMS @F1@
0 @I3@ INDI
1 NAME Maria /BAUER/
1 BIRT
2 DATE 1 JAN 1850
1 DEAT
2 DATE 10 JAN 1850
2 AGE 9d
0 @F1@ FAM
1 HUSB @I2@
1 WIFE @I1@
1 MARR
2 DATE 12 JUN 1845
2 HUSB
3 AGE 30d
0 TRLR
",
    )
    .unwrap();
    let issues = quality::run(&g);
    let of = |code| -> Vec<(String, Vec<usize>)> {
        let mut v: Vec<_> =
            issues.iter().filter(|i| i.code == code).map(|i| (i.xref.clone(), i.path.clone())).collect();
        v.sort();
        v
    };
    // 89 days at 89 years and a husband's 30 at 30 are years; 6 at 89 years is another mistake; a
    // baby's 9 days are right.
    assert_eq!(of("age_read_as_days"), [("F1".to_string(), vec![2, 1]), ("I1".to_string(), vec![2])]);
    assert_eq!(of("age_mismatch"), [("I1".to_string(), vec![3])]);
    assert_eq!(quality::category("age_read_as_days"), Category::Dates);

    let days: Vec<_> = issues.into_iter().filter(|i| i.code == "age_read_as_days").collect();
    assert_eq!(g.fix_issues(&days), 2);
    assert_eq!(g.get("I1").unwrap().path_val(&["DEAT", "AGE"]), Some("89y"));
    assert_eq!(g.get("F1").unwrap().path_val(&["MARR", "HUSB", "AGE"]), Some("30y"));
    assert_eq!(g.get("I1").unwrap().path_val(&["BURI", "AGE"]), Some("6d"));
}

#[test]
fn a_merge_closes_the_leads_it_fills_in_the_same_pass() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Josef /BAUER/
1 FAMS @F1@
1 FAMS @F2@
0 @I2@ INDI
1 NAME Anna /HOFER/
1 FAMS @F1@
1 FAMS @F2@
0 @I3@ INDI
1 NAME Maria /BAUER/
1 FAMC @F2@
0 @F1@ FAM
1 HUSB @I1@
1 WIFE @I2@
1 _GR_TASK MARR
2 _GR_STAT PLANNED
0 @F2@ FAM
1 HUSB @I1@
1 WIFE @I2@
1 CHIL @I3@
1 MARR
2 DATE 1845
2 SOUR @S1@
0 @S1@ SOUR
1 TITL Register
0 TRLR
",
    )
    .unwrap();
    let all: Vec<_> = quality::run(&g).into_iter().filter(|i| i.code == "same_couple").collect();
    assert_eq!(all.len(), 1);
    g.fix_issues(&all);
    // The lead of F1 now sits beside the cited marriage of F2: closed by the same fix.
    assert!(quality::run(&g).iter().all(|i| i.code != "stale_lead"));
    use gedcom::leads::Goal;
    use gedcom::research_log::TaskState;
    assert_eq!(g.research_task("F2", Goal::Marriage).unwrap().state, TaskState::Found);
}

#[test]
fn a_web_address_in_a_reference_moves_to_the_web_link() {
    let mut g = Gedcom::parse(
        "0 HEAD
1 GEDC
2 VERS 7.0
0 @I1@ INDI
1 NAME Anna /HOFER/
1 BAPM
2 DATE 19 MAY 1819
2 SOUR @S1@
3 PAGE p.122, vue 123 (https://data.matricula-online.eu/de/x/002_01/?pg=123)
1 DEAT
2 SOUR @S1@
3 PAGE ARK https://archives.example.org/ark:/1/v5
1 BURI
2 SOUR @S1@
3 PAGE acte 4, vue 9
0 @S1@ SOUR
1 TITL Kammern — Registres paroissiaux
0 TRLR
",
    )
    .unwrap();
    let issues: Vec<_> = quality::run(&g).into_iter().filter(|i| i.code == "url_in_page").collect();
    let paths: Vec<Vec<usize>> = issues.iter().map(|i| i.path.clone()).collect();
    assert_eq!(paths.len(), 2);
    assert!(paths.contains(&vec![1, 1]) && paths.contains(&vec![2, 0]));
    assert_eq!(quality::category("url_in_page"), Category::Citations);

    assert_eq!(g.fix_issues(&issues), 2);
    let r = g.get("I1").unwrap();
    assert_eq!(r.path_val(&["BAPM", "SOUR", "PAGE"]), Some("p.122, vue 123"));
    // A reference that was only the address goes.
    assert!(r.child("DEAT").unwrap().child("SOUR").unwrap().child("PAGE").is_none());
    assert_eq!(r.path_val(&["BURI", "SOUR", "PAGE"]), Some("acte 4, vue 9"));
    let links: Vec<String> = g.web_links("S1").into_iter().map(|l| l.url).collect();
    assert_eq!(links.len(), 2);
    assert!(links.iter().any(|u| u.ends_with("?pg=123")));
    assert!(quality::run(&g).iter().all(|i| i.code != "url_in_page"));
}
