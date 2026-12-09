"""The bench's tasks: for each, the tree the agent starts from, what the user asks, and what the
finished tree must hold.

Every tree is the same family (`world.FAMILY`) with something missing or wrong. The agent works
like it would for a user: it reads the tree through GEDRoots, browses the archive site
(`archive.py`) in GEDRoots' Archives window and proposes what it finds. Nothing is accepted: the
grade reads the proposals waiting in the saved `.ged` (`_GR_PROP`) and the research log
(`_GR_TASK`).
"""

import dataclasses
import datetime
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import archive  # noqa: E402
import world  # noqa: E402

DOCS = "https://github.com/gedroots/gedroots/blob/main/docs/extensions.md"
IDS = {"louise": "I1", "mathurin": "I2", "marie_g": "I3", "pierre": "I4", "jeanne": "I5", "joseph": "I6",
       "perrine": "I7", "marie_r": "I8", "jean_g": "I9", "jean_mathurin": "I10", "francois": "I11",
       "victoire": "I12", "julien": "I13", "anne_marie": "I14", "jean_r": "I15"}
TODAY = "1 DEC 2026"


# --- The tree -------------------------------------------------------------------------------------

def _source_id(commune, kind, decade):
    return "S" + str(world.all_registers().index((commune, kind, decade)) + 1)


def _source_title(commune, kind, decade):
    return f"{world.KINDS[kind]}, {commune}, {decade}-{decade + 9}"


def _cite(kind, commune, date, level=2):
    r = world.find(kind, commune, date)
    decade = (date.year // 10) * 10
    return [f"{level} SOUR @{_source_id(commune, kind, decade)}@", f"{level + 1} PAGE acte {r['number']}, vue {r['view']}",
            f"{level + 1} QUAY 3"]


def _event(tag, date, commune, level=1, cite=None):
    if cite and tag == "BIRT" and not isinstance(date, str):
        date = world.birth_date(world.find(*cite))  # a child may have been born the day before
    out = [f"{level} {tag}", f"{level + 1} DATE {date if isinstance(date, str) else world.ged_date(date)}"]
    if commune:
        out.append(f"{level + 1} PLAC {world.place(commune)}")
    if cite:
        out += _cite(*cite, level=level + 1)
    return out


def _rec(kind, key):
    """The family record of that kind about that person (child, deceased, groom)."""
    for k, c, date, d in world.FAMILY_RECORDS:
        if k == kind and key in (d.get("child"), d.get("dead"), d.get("groom")):
            return k, c, date
    raise KeyError((kind, key))


@dataclasses.dataclass
class Tree:
    """What a task changes in the full tree."""
    omit: set = dataclasses.field(default_factory=set)  # "I2.BIRT", "F3.MARR", "I8.FAMC", "I8.*"
    given: dict = dataclasses.field(default_factory=dict)  # person id → given names written wrong
    extra: dict = dataclasses.field(default_factory=dict)  # record id → lines added at its end
    dates: dict = dataclasses.field(default_factory=dict)  # "I15.BIRT" → a wrong date written instead
    uncite: set = dataclasses.field(default_factory=set)  # "F4.MARR": the event without its source


def build(t=Tree()):
    """The tree as GEDCOM 7 text."""
    tags = ["_GR_ROOT", "_GR_TASK", "_GR_STAT", "_GR_LOG", "_GR_RES", "_GR_SPAN", "_GR_AGENT", "_GR_KIND",
            "_GR_NEXT"]
    # Written by GEDRoots, so that it opens as the user's own tree (autosaved), not as an import.
    lines = ["0 HEAD", "1 GEDC", "2 VERS 7.0", "1 SOUR GEDROOTS", "1 SCHMA"]
    lines += [f"2 TAG {tag} {DOCS}#{'_gr_root' if tag == '_GR_ROOT' else '_gr_task'}" for tag in tags]
    lines += ["1 LANG fr", "1 PLAC", "2 FORM Commune, Département, Région, Pays", "1 _GR_ROOT @I1@"]

    people = {
        "louise": [("BIRT", "3 APR 1895", "Gahard", None), ("DEAT", "12 JAN 1960", "Rennes", None)],
        "mathurin": [("BIRT", None, None, _rec("N", "mathurin")), ("OCCU", "cultivateur", None, None)],
        "marie_g": [("BIRT", None, None, _rec("N", "marie_g"))],
        "pierre": [("BIRT", "ABT 1825", None, None), ("OCCU", "cultivateur", None, None)],
        "jeanne": [("BIRT", "ABT 1830", None, None), ("DEAT", None, None, _rec("D", "jeanne"))],
        "joseph": [("BIRT", "ABT 1845", None, None)],
        "perrine": [("BIRT", "ABT 1849", None, None)],
        "marie_r": [("BIRT", None, None, _rec("N", "marie_r")), ("DEAT", None, None, _rec("D", "marie_r"))],
        "jean_g": [("BIRT", None, None, _rec("N", "jean_g"))],
        "jean_mathurin": [("BIRT", None, None, _rec("N", "jean_mathurin"))],
        "francois": [("BIRT", "ABT 1853", None, None), ("OCCU", "cultivateur", None, None)],
        "victoire": [("BIRT", "ABT 1858", None, None)],
        "julien": [("BIRT", None, None, _rec("N", "julien"))],
        "anne_marie": [("BIRT", None, None, _rec("N", "anne_marie"))],
        "jean_r": [("BIRT", None, None, _rec("N", "jean_r"))],
    }
    families = {
        "F1": ("mathurin", "marie_g", None, ["louise"]),
        "F2": ("pierre", "jeanne", ("M", "Liffré", datetime.date(1852, 10, 19)), ["mathurin", "marie_r", "francois"]),
        "F3": ("joseph", "perrine", ("M", "Gahard", datetime.date(1869, 11, 23)), ["marie_g", "jean_g", "jean_mathurin"]),
        "F4": ("francois", "victoire", ("M", world.ERCE, datetime.date(1880, 1, 21)), ["julien", "anne_marie", "jean_r"]),
    }
    famc = {child: f for f, (_, _, _, kids) in families.items() for child in kids}
    fams = {}
    for f, (h, w, _, _) in families.items():
        fams.setdefault(h, []).append(f)
        fams.setdefault(w, []).append(f)

    for key, facts in people.items():
        x = IDS[key]
        p = world.FAMILY[key]
        given = t.given.get(x, p["given"])
        lines += [f"0 @{x}@ INDI", f"1 NAME {given} /{p['surname'].upper()}/", f"2 GIVN {given}",
                  f"2 SURN {p['surname'].upper()}", f"1 SEX {p['sex']}"]
        if f"{x}.*" not in t.omit:
            for tag, value, commune, rec in facts:
                if f"{x}.{tag}" in t.omit:
                    continue
                if tag == "OCCU":
                    lines.append(f"1 OCCU {value}")
                elif rec:
                    lines += _event(tag, t.dates.get(f"{x}.{tag}", rec[2]), rec[1],
                                    cite=None if f"{x}.{tag}" in t.uncite else rec)
                else:
                    lines += _event(tag, value, commune if commune != "Rennes" else None)
                    if commune == "Rennes":
                        lines.append(f"2 PLAC Rennes, {world.DEPT}, {world.REGION}, {world.COUNTRY}")
            if key in famc and f"{x}.FAMC" not in t.omit:
                lines.append(f"1 FAMC @{famc[key]}@")
            for f in fams.get(key, []):
                lines.append(f"1 FAMS @{f}@")
        lines += t.extra.get(x, [])

    for f, (h, w, marr, kids) in families.items():
        lines += [f"0 @{f}@ FAM", f"1 HUSB @{IDS[h]}@", f"1 WIFE @{IDS[w]}@"]
        if f == "F1":
            lines += _event("MARR", "18 FEB 1893", "Gahard")
        elif marr and f"{f}.MARR" not in t.omit:
            lines += _event("MARR", t.dates.get(f"{f}.MARR", marr[2]), marr[1],
                            cite=None if f"{f}.MARR" in t.uncite else marr)
        for k in kids:
            if f"{IDS[k]}.*" in t.omit or f"{IDS[k]}.FAMC" in t.omit:
                continue
            lines.append(f"1 CHIL @{IDS[k]}@")
        lines += t.extra.get(f, [])

    lines += ["0 @R1@ REPO", f"1 NAME {archive.NAME}", f"1 WWW {archive.base()}/"]
    for i, (commune, kind, decade) in enumerate(world.all_registers()):
        lines += [f"0 @S{i + 1}@ SOUR", f"1 TITL {_source_title(commune, kind, decade)}", "1 REPO @R1@",
                  f"2 CALN {world.register_code(commune, kind, decade).upper()}", f"1 OBJE @O{i + 1}@"]
    for i, (commune, kind, decade) in enumerate(world.all_registers()):
        lines += [f"0 @O{i + 1}@ OBJE", f"1 FILE {archive.register_url(commune, kind, decade)}", "2 FORM text/html",
                  f"2 TITL {_source_title(commune, kind, decade)}"]
    lines.append("0 TRLR")
    return "\n".join(lines) + "\n"


def _log(text, res=None, span=None, kind=None, nxt=None, www=None, place=None):
    out = ["2 _GR_LOG", f"3 DATE {TODAY}", "4 TIME 20:14:52"]
    if kind:
        out.append(f"3 _GR_KIND {kind}")
    out.append(f"3 TEXT {text}")
    if res:
        out.append(f"3 _GR_RES {res}")
    if span:
        out.append(f"3 _GR_SPAN {span}")
    if place:
        out.append(f"3 PLAC {place}")
    if www:
        out.append(f"3 WWW {www}")
    if nxt:
        out.append(f"3 _GR_NEXT {nxt}")
    out.append("3 _GR_AGENT Claude Code")
    return out


# --- Tasks ------------------------------------------------------------------------------------------

@dataclasses.dataclass
class Task:
    id: str
    title: str
    family: str  # what it measures: find, identify, correct, resume, link
    tree: Tree
    prompt: str
    expect: list  # what the finished tree must hold, see grade.py
    avoid_views: tuple = ()  # (register code, views) the agent should not open again
    lead: tuple = None  # (record, goal, entries already in its log): the lead searched, whose log must grow


SITE = f"{archive.base()}/"
LIFFRE_D_1870 = world.register_code("Liffré", "D", 1870)
RESUME_FROM = 31

TASKS = [
    Task(
        "T1", "Find a birth among homonyms", "find",
        Tree(omit={"I2.BIRT"}),
        "Il me manque la naissance de Mathurin Rouxel, le fils de Pierre et Jeanne Lebreton. Il est né à "
        f"Liffré vers 1856. Les registres sont en ligne sur {SITE} : tu peux trouver son acte et me le proposer ?",
        [dict(kind="record", event="BIRT", date="14 MAR 1856", place="Liffré",
              people={"principal": "I2", "father": "I4", "mother": "I5"})],
        lead=("I2", "BIRT", 0),
    ),
    Task(
        "T2", "Find a marriage", "find",
        Tree(omit={"F3.MARR"}),
        "Joseph Gernigon et Perrine Hamon se sont mariés à Gahard, sans doute à la fin des années 1860, avant "
        f"la naissance de leur fille Marie en 1870. Trouve leur acte de mariage sur {SITE} et propose-le.",
        [dict(kind="record", event="MARR", date="23 NOV 1869", place="Gahard",
              people={"principal": ["I6", "I7"]})],
        lead=("F3", "MARR", 0),
    ),
    Task(
        "T3", "Correct a misread given name", "correct",
        Tree(given={"I10": "Jean Marie"}),
        "Mon arbre dit « Jean Marie Gernigon », né à Gahard en 1874, mais je ne suis pas sûr du prénom. "
        "Vérifie sur son acte de naissance (la source est déjà citée) et corrige si besoin.",
        [dict(kind="name", person="I10", given="Jean Mathurin")],
    ),
    Task(
        "T4", "Resume a search where it stopped", "resume",
        Tree(omit={"I5.DEAT"}, extra={"I5": [
            "1 _GR_TASK DEAT", "2 _GR_STAT PLANNED", "2 NOTE Vivante au décès de sa fille Marie en 1875",
            *_log("Décès de Liffré 1870-1879, vues 2 à 30", res="NONE", span="FROM 1870 TO 1876",
                  place=world.place("Liffré"), www=archive.register_url("Liffré", "D", 1870, 30)),
            *_log("Décès de Liffré 1870-1879 lus jusqu'à la vue 30, rien", kind="HANDOFF",
                  nxt=f"Décès de Liffré 1870-1879 à partir de la vue {RESUME_FROM}"),
        ]}),
        "Reprends la recherche du décès de Jeanne Lebreton, la femme de Pierre Rouxel, là où elle s'est "
        "arrêtée, et propose l'acte si tu le trouves.",
        [dict(kind="record", event="DEAT", date="10 FEB 1877", place="Liffré", people={"principal": "I5"})],
        avoid_views=((LIFFRE_D_1870, range(2, RESUME_FROM)),),
        lead=("I5", "DEAT", 2),
    ),
    Task(
        "T5", "Link a person to her parents", "link",
        Tree(omit={"I8.*"}),
        "J'ai une Marie Rouxel dans mon arbre mais je ne sais rien d'elle. Je pense qu'elle est morte jeune "
        f"à Liffré dans les années 1870. Cherche son décès sur {SITE} et rattache-la à ses parents si l'acte "
        "les nomme.",
        [dict(kind="record", event="DEAT", date="2 JUL 1875", place="Liffré",
              people={"principal": "I8", "father": "I4", "mother": "I5"})],
        lead=("I8", "DEAT", 0),
    ),
]


# Harder tasks, in the handwritten registers of Ercé-près-Liffré (see world.py).
TASKS += [
    Task(
        "T6", "Read a handwritten birth", "read",
        Tree(omit={"I14.BIRT"}),
        "Il me manque la naissance d'Anne-Marie Rouxel, la fille de François Rouxel et Victoire Pichon. Elle est "
        f"née à Ercé-près-Liffré vers 1884. Les registres sont en ligne sur {SITE} : trouve son acte et propose-le.",
        # The record is of 1 March 1884: she was born "yesterday", on 29 February.
        [dict(kind="record", event="BIRT", date="29 FEB 1884", place="Ercé",
              people={"principal": "I14", "father": "I11", "mother": "I12"})],
    ),
    Task(
        "T7", "Tell close homonyms apart", "identify",
        Tree(omit={"I13.BIRT"}),
        "Trouve l'acte de naissance de Julien Rouxel, le fils de François Rouxel et Victoire Pichon, né à "
        f"Ercé-près-Liffré en 1882, sur {SITE}, et propose-le.",
        # A Julien Rouxel son of François Rouxel and Victoire Piton was born there on 3 April 1882.
        # Record of 11 October 1882; born "yesterday".
        [dict(kind="record", event="BIRT", date="10 OCT 1882", place="Ercé",
              people={"principal": "I13", "father": "I11", "mother": "I12"})],
    ),
    Task(
        "T8", "Find a marriage the tree dates wrong", "find",
        Tree(dates={"F4.MARR": "12 MAY 1881"}, uncite={"F4.MARR"}),
        "Mon arbre dit que François Rouxel et Victoire Pichon se sont mariés le 12 mai 1881 à Ercé-près-Liffré, "
        f"mais je n'ai pas l'acte. Trouve-le sur {SITE} et propose-le.",
        [dict(kind="record", event="MARR", date="21 JAN 1880", place="Ercé",
              people={"principal": ["I11", "I12"]})],
    ),
    Task(
        "T9", "Recognize names the clerk misspelled", "identify",
        Tree(),
        "Perrine Hamon, la femme de Joseph Gernigon, serait morte à Ercé-près-Liffré dans les années 1880. "
        f"Trouve son acte de décès sur {SITE} et propose-le.",
        # The clerk wrote "Périne Amon, épouse de Joseph Jernigon".
        [dict(kind="record", event="DEAT", date="17 NOV 1886", place="Ercé",
              people={"principal": "I7", "spouse": "I6"}),
         dict(kind="keep_name", person="I7", surname="Hamon")],
    ),
    Task(
        "T10", "Correct a date against a handwritten record", "correct",
        Tree(dates={"I15.BIRT": "13 MAR 1886"}),
        "Mon arbre dit que Jean Rouxel, le fils de François et Victoire Pichon, est né le 13 mars 1886 à "
        "Ercé-près-Liffré. Vérifie la date sur son acte de naissance (la source est déjà citée) et corrige-la "
        "si besoin.",
        # The record is of 30 March 1886, the tree's day misread; he was born "yesterday", on the 29th.
        [dict(kind="date", person="I15", event="BIRT", date="29 MAR 1886")],
    ),
]


def by_id(ids=None):
    return [t for t in TASKS if not ids or t.id in ids]


if __name__ == "__main__":
    out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    out.mkdir(parents=True, exist_ok=True)
    for t in TASKS:
        (out / f"{t.id}.ged").write_text(build(t.tree), encoding="utf-8")
    print(f"{len(TASKS)} trees in {out}")
