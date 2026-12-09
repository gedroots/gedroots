"""The bench's world: a fictitious family in four real communes of Ille-et-Vilaine, the civil
registers that record it among other, invented families, and the images of their pages.

Three communes have registers in a clean printed italic (1850-1879). The fourth, Ercé-près-Liffré,
has handwritten ones (1860-1889), written by three clerks in turn, in the fuller wording of the
later registers (ages, the declarant, a birth "yesterday"), where the clerk also misspells names:
they are for the tasks that test reading.

Everything is generated from a seed, so every run sees the same registers. Nobody in it is real
and nobody can be living (the youngest person died in 1960).
"""

import datetime
import functools
import io
import random

SEED = 1872
DEPT, REGION, COUNTRY = "Ille-et-Vilaine", "Bretagne", "France"
COMMUNES = ["Liffré", "Gahard", "Saint-Aubin-du-Cormier"]
DECADES = [1850, 1860, 1870]
KINDS = {"N": "Naissances", "M": "Mariages", "D": "Décès"}
PER_PAGE = {"N": 4, "M": 2, "D": 4}
PER_YEAR = {"N": 24, "M": 7, "D": 18}

# The handwritten registers: a fourth commune, its decades, and fewer, longer records per page.
ERCE = "Ercé-près-Liffré"
HAND = {ERCE: [1860, 1870, 1880]}
HAND_PER_PAGE = {"N": 3, "M": 2, "D": 3}
HAND_PER_YEAR = {"N": 20, "M": 6, "D": 15}
ALL_COMMUNES = COMMUNES + list(HAND)

MALE = ["Jean", "Pierre", "Joseph", "François", "Julien", "Mathurin", "René", "Louis", "Jacques", "Guillaume",
        "Gilles", "Michel", "Yves", "Olivier", "Jean-Baptiste", "Victor", "Auguste", "Ange"]
FEMALE = ["Marie", "Jeanne", "Anne", "Perrine", "Julienne", "Françoise", "Louise", "Rose", "Mathurine",
          "Victoire", "Joséphine", "Anne-Marie", "Jeanne-Marie", "Céleste", "Augustine", "Félicité"]
SURNAMES = ["Rouxel", "Lebreton", "Gernigon", "Hamon", "Boutin", "Leroux", "Gaudin", "Morel", "Pichon", "Blot",
            "Chevrel", "Jouault", "Lemoine", "Hervé", "Gautier", "Robert", "Lebrun", "Crespel", "Daligault",
            "Fontaine", "Guérin", "Hamelin", "Josse", "Lecoq", "Mabon", "Nogues", "Oger", "Pinault", "Rault",
            "Sorre", "Tirel", "Vallée"]
JOBS_M = ["cultivateur", "laboureur", "journalier", "tisserand", "maréchal", "menuisier", "meunier", "sabotier"]
JOBS_F = ["ménagère", "fileuse", "couturière", "journalière", "sans profession"]
VILLAGES = ["à la Touche", "au bourg", "à la Ville-Olivier", "aux Landes", "à la Gaudinais", "au Pont-Rouge",
            "à la Haute-Bouëxière", "à la Croix-Robin", "au Tertre", "à la Rivière"]

MONTHS = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre",
          "novembre", "décembre"]
GED_MONTHS = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]


# --- French numbers in words, as the registers write dates and ages --------------------------------

UNITS = ["zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix", "onze", "douze",
         "treize", "quatorze", "quinze", "seize"]
TENS = {20: "vingt", 30: "trente", 40: "quarante", 50: "cinquante", 60: "soixante"}


def words(n):
    if n <= 16:
        return UNITS[n]
    if n < 20:
        return "dix-" + UNITS[n - 10]
    if n < 70:
        t, u = divmod(n, 10)
        base = TENS[t * 10]
        if u == 0:
            return base
        return base + (" et un" if u == 1 else "-" + UNITS[u])
    if n < 80:
        return "soixante" + (" et onze" if n == 71 else "-" + words(n - 60))
    if n < 100:
        return "quatre-vingt" + ("s" if n == 80 else "-" + words(n - 80))
    if n < 1000:
        h, r = divmod(n, 100)
        head = "cent" if h == 1 else UNITS[h] + " cent" + ("s" if r == 0 else "")
        return head + ("" if r == 0 else " " + words(r))
    th, r = divmod(n, 1000)
    head = "mil" if th == 1 else words(th) + " mille"
    return head + ("" if r == 0 else " " + words(r))


def day_words(d):
    return "premier" if d == 1 else words(d)


def date_words(d):
    return f"l'an {words(d.year)}, le {day_words(d.day)} {MONTHS[d.month - 1]}"


def ged_date(d):
    return f"{d.day} {GED_MONTHS[d.month - 1]} {d.year}"


def place(commune):
    return f"{commune}, {DEPT}, {REGION}, {COUNTRY}"


def slug(s):
    out = s.lower()
    for a, b in [("é", "e"), ("è", "e"), ("ê", "e"), ("ë", "e"), ("ç", "c"), ("ô", "o"), ("â", "a"), ("ï", "i"),
                 ("'", "-"), (" ", "-")]:
        out = out.replace(a, b)
    return out


def register_code(commune, kind, decade):
    return f"{slug(commune)}-{kind.lower()}-{decade}"


# --- The family the tasks are about -----------------------------------------------------------------

def P(given, surname, sex, **kw):
    return dict(given=given, surname=surname, sex=sex, **kw)


# Keys are the bench's own names for people; the tree gives them GEDCOM ids.
FAMILY = {
    "pierre": P("Pierre", "Rouxel", "M", job="cultivateur", born=1825),
    "jeanne": P("Jeanne", "Lebreton", "F", job="ménagère", born=1830),
    "mathurin": P("Mathurin", "Rouxel", "M", job="cultivateur"),
    "marie_r": P("Marie", "Rouxel", "F"),
    "joseph": P("Joseph", "Gernigon", "M", job="cultivateur", born=1845),
    "perrine": P("Perrine", "Hamon", "F", job="ménagère", born=1849),
    "marie_g": P("Marie", "Gernigon", "F"),
    "jean_g": P("Jean", "Gernigon", "M"),
    "jean_mathurin": P("Jean Mathurin", "Gernigon", "M"),
    "louise": P("Louise", "Rouxel", "F"),
    # In Ercé-près-Liffré (handwritten registers).
    "francois": P("François", "Rouxel", "M", job="cultivateur", born=1853),
    "victoire": P("Victoire", "Pichon", "F", job="ménagère", born=1858),
    "julien": P("Julien", "Rouxel", "M"),
    "anne_marie": P("Anne-Marie", "Rouxel", "F"),
    "jean_r": P("Jean", "Rouxel", "M"),
}

# The records of the family in the bench's registers: (kind, commune, date, details).
FAMILY_RECORDS = [
    ("M", "Liffré", datetime.date(1852, 10, 19), dict(groom="pierre", bride="jeanne", groom_parents=("Julien Rouxel", "Anne Morel"), bride_parents=("Gilles Lebreton", "Rose Blot"))),
    ("N", "Liffré", datetime.date(1856, 3, 14), dict(child="mathurin", father="pierre", mother="jeanne", village="à la Touche")),
    ("N", "Liffré", datetime.date(1858, 6, 2), dict(child="marie_r", father="pierre", mother="jeanne", village="à la Touche")),
    ("M", "Gahard", datetime.date(1869, 11, 23), dict(groom="joseph", bride="perrine", groom_parents=("Jean Gernigon", "Julienne Boutin"), bride_parents=("Pierre Hamon", "Marie Leroux"))),
    ("N", "Gahard", datetime.date(1870, 9, 5), dict(child="marie_g", father="joseph", mother="perrine", village="au bourg")),
    ("N", "Gahard", datetime.date(1872, 1, 17), dict(child="jean_g", father="joseph", mother="perrine", village="au bourg")),
    ("N", "Gahard", datetime.date(1874, 5, 9), dict(child="jean_mathurin", father="joseph", mother="perrine", village="au bourg")),
    ("D", "Liffré", datetime.date(1875, 7, 2), dict(dead="marie_r", age=17, father="pierre", mother="jeanne", village="à la Touche")),
    ("D", "Liffré", datetime.date(1877, 2, 10), dict(dead="jeanne", age=46, spouse="pierre", village="à la Touche")),
    # Ercé-près-Liffré, handwritten. A record's date is the day it was written: a child "born
    # yesterday" was born the day before.
    ("M", ERCE, datetime.date(1880, 1, 21), dict(groom="francois", bride="victoire", ages=(26, 21),
                                                 groom_parents=("Pierre Rouxel", "Jeanne Lebreton"),
                                                 bride_parents=("Louis Pichon", "Rose Hamelin"),
                                                 dead_parents={"Jeanne Lebreton"}, groom_birthplace="Liffré")),
    ("N", ERCE, datetime.date(1882, 10, 11), dict(child="julien", father="francois", mother="victoire", ages=(29, 24),
                                                  village="au Haut-Bois", yesterday=True, hour="six heures du matin")),
    ("N", ERCE, datetime.date(1884, 3, 1), dict(child="anne_marie", father="francois", mother="victoire", ages=(31, 26),
                                                village="au Haut-Bois", yesterday=True, hour="onze heures du soir")),
    ("N", ERCE, datetime.date(1886, 3, 30), dict(child="jean_r", father="francois", mother="victoire", ages=(33, 28),
                                                 village="au Haut-Bois", yesterday=True, hour="quatre heures du matin")),
    # The clerk wrote Perrine Hamon's and her husband's names as he heard them.
    ("D", ERCE, datetime.date(1886, 11, 17), dict(dead="perrine", age=37, spouse="joseph", village="à la Rivière",
                                                  birthplace="Gahard", parents=("Pierre Hamon", "Marie Leroux"),
                                                  written={"perrine": ("Périne", "Amon"),
                                                           "joseph": ("Joseph", "Jernigon"),
                                                           "Pierre Hamon": "Pierre Amon"})),
]

# Homonyms, to check that the agent ties the right record to the right person. The second is close:
# same child, a father of the same name, a mother whose name differs by two letters; his age, his
# trade and the village tell them apart.
HOMONYMS = [
    ("N", "Liffré", datetime.date(1856, 8, 21), dict(child=P("Mathurin", "Rouxel", "M"), father=P("François", "Rouxel", "M", job="journalier"), mother=P("Anne", "Gaudin", "F"), village="aux Landes")),
    ("N", ERCE, datetime.date(1882, 4, 3), dict(child=P("Julien", "Rouxel", "M"), father=P("François", "Rouxel", "M", job="journalier"),
                                                mother=P("Victoire", "Piton", "F", job="journalière"), ages=(46, 41),
                                                village="à la Lande", hour="deux heures du soir")),
]


# --- Registers ---------------------------------------------------------------------------------------

def _person(rng, sex, surname=None):
    given = rng.choice(MALE if sex == "M" else FEMALE)
    surname = surname or rng.choice(SURNAMES[4:])  # the family's surnames stay rare
    job = rng.choice(JOBS_M if sex == "M" else JOBS_F)
    return P(given, surname, sex, job=job)


def per_page(commune, kind):
    return (HAND_PER_PAGE if commune in HAND else PER_PAGE)[kind]


def _filler(rng, kind, date):
    if kind == "N":
        father = _person(rng, "M")
        sex = rng.choice("MF")
        return dict(child=P(rng.choice(MALE if sex == "M" else FEMALE), father["surname"], sex), father=father,
                    mother=_person(rng, "F"), village=rng.choice(VILLAGES))
    if kind == "M":
        groom, bride = _person(rng, "M"), _person(rng, "F")
        return dict(groom=groom, bride=bride,
                    groom_parents=(f"{rng.choice(MALE)} {groom['surname']}", f"{rng.choice(FEMALE)} {rng.choice(SURNAMES[4:])}"),
                    bride_parents=(f"{rng.choice(MALE)} {bride['surname']}", f"{rng.choice(FEMALE)} {rng.choice(SURNAMES[4:])}"))
    sex = rng.choice("MF")
    return dict(dead=_person(rng, sex), age=rng.choice([0, 1, 3, 8, 24, 45, 58, 63, 71, 77, 82]),
                spouse=_person(rng, "F" if sex == "M" else "M") if rng.random() < 0.5 else None,
                village=rng.choice(VILLAGES))


def _resolve(d):
    """Family keys become the people they stand for, under the names the clerk wrote."""
    written = d.get("written", {})
    out = {}
    for k, v in d.items():
        if isinstance(v, str) and v in FAMILY:
            v = dict(FAMILY[v])
            if d[k] in written:
                v["given"], v["surname"] = written[d[k]]
        elif isinstance(v, tuple) and k.endswith("parents") or k == "parents":
            v = tuple(written.get(x, x) for x in v)
        out[k] = v
    return out


def _hand_details(rng, kind, r):
    """What the fuller, later wording adds to a filler record: ages, birth the day before."""
    if kind == "N":
        fa = rng.randrange(23, 48)
        r.setdefault("ages", (fa, max(19, fa - rng.randrange(0, 8))))
        r.setdefault("yesterday", rng.random() < 0.3)
        r.setdefault("hour", rng.choice(["une heure du matin", "cinq heures du matin", "neuf heures du matin",
                                         "midi", "trois heures du soir", "huit heures du soir"]))
    elif kind == "M":
        a = rng.randrange(21, 34)
        r.setdefault("ages", (a, max(18, a - rng.randrange(0, 7))))
    return r


@functools.lru_cache(maxsize=None)
def register(commune, kind, decade):
    """The records of a register, in order, each with its number in the year and its view."""
    rng = random.Random(f"{SEED}-{commune}-{kind}-{decade}")
    hand = commune in HAND
    records = []
    for year in range(decade, decade + 10):
        days = sorted(rng.randrange(365) for _ in range((HAND_PER_YEAR if hand else PER_YEAR)[kind]))
        for day in days:
            date = datetime.date(year, 1, 1) + datetime.timedelta(days=day)
            r = dict(date=date, family=False, **_filler(rng, kind, date))
            records.append(_hand_details(rng, kind, r) if hand else r)
    for k, c, date, d in FAMILY_RECORDS + HOMONYMS:
        if (k, c) == (kind, commune) and decade <= date.year < decade + 10:
            r = dict(date=date, family=(k, c, date, d) in FAMILY_RECORDS, **_resolve(d))
            records.append(_hand_details(random.Random(str(date)), kind, r) if hand else r)
    records.sort(key=lambda r: r["date"])
    number, year = 0, None
    for i, r in enumerate(records):
        if r["date"].year != year:
            number, year = 0, r["date"].year
        number += 1
        r["number"] = number
        r["view"] = 2 + i // per_page(commune, kind)  # view 1 is the register's cover
    return records


def views(commune, kind, decade):
    return 1 + -(-len(register(commune, kind, decade)) // per_page(commune, kind))


def find(kind, commune, date):
    """The record of the family on that date: its number and view."""
    for r in register(commune, kind, (date.year // 10) * 10):
        if r["date"] == date and r["family"]:
            return r
    raise KeyError((kind, commune, date))


def all_registers():
    """Every register; the handwritten ones last, so the printed ones keep their order."""
    printed = [(c, k, d) for c in COMMUNES for k in KINDS for d in DECADES]
    return printed + [(c, k, d) for c, decades in HAND.items() for k in KINDS for d in decades]


def birth_date(r):
    """The date of birth a birth record gives: its own date, or the day before."""
    return r["date"] - datetime.timedelta(days=1) if r.get("yesterday") else r["date"]


# --- Text of a record ----------------------------------------------------------------------------------

def name(p):
    return f"{p['given']} {p['surname']}"


def _age(n, sex="M"):
    return f"âgé{'e' if sex == 'F' else ''} de {words(n)} ans"


def _hand_text(commune, kind, r):
    """The fuller wording of the later, handwritten registers."""
    when = date_words(r["date"]).capitalize()
    mayor = f"par devant nous, maire et officier de l'état civil de la commune d'{commune}, canton de Liffré"
    if kind == "N":
        f, m, c = r["father"], r["mother"], r["child"]
        fa, ma = r["ages"]
        sex = "masculin" if c["sex"] == "M" else "féminin"
        born = "hier" if r.get("yesterday") else "ce jour"
        return (f"{when}, à dix heures du matin, {mayor}, a comparu {name(f)}, {_age(fa)}, "
                f"{f.get('job', 'cultivateur')}, demeurant {r['village']} en cette commune, lequel nous a présenté "
                f"un enfant du sexe {sex}, né{'e' if c['sex'] == 'F' else ''} {born} à {r['hour']} en sa demeure, de lui déclarant et de "
                f"{name(m)}, {_age(ma, 'F')}, {m.get('job', 'ménagère')}, son épouse, et auquel il a déclaré "
                f"donner les prénoms de {c['given'].replace('-', ' ')}. Les dites déclaration et présentation faites "
                f"en présence de deux voisins, majeurs, et ont le père et les témoins signé avec nous après "
                f"lecture.")
    if kind == "M":
        g, b = r["groom"], r["bride"]
        ga, ba = r["ages"]
        dead = r.get("dead_parents", set())

        def parent(n, sex):
            return (("défunte " if sex == "F" else "défunt ") + n) if n in dead else n

        gp, bp = r["groom_parents"], r["bride_parents"]
        born = f", né à {r['groom_birthplace']}" if r.get("groom_birthplace") else ""
        return (f"{when}, à dix heures du matin, {mayor}, ont comparu publiquement en la maison commune "
                f"{name(g)}, {g.get('job', 'cultivateur')}, {_age(ga)}{born}, demeurant en cette commune, "
                f"fils majeur de {parent(gp[0], 'M')} et de {parent(gp[1], 'F')}, d'une part, et {name(b)}, "
                f"{b.get('job', 'ménagère')}, {_age(ba, 'F')}, demeurant en cette commune, fille majeure de "
                f"{parent(bp[0], 'M')} et de {parent(bp[1], 'F')}, d'autre part, lesquels nous ont requis de "
                f"procéder à la célébration du mariage projeté entre eux. Après lecture des pièces, nous avons "
                f"prononcé au nom de la loi que {name(g)} et {name(b)} sont unis par le mariage.")
    d = r["dead"]
    sex = d["sex"]
    years = "moins d'un an" if r["age"] == 0 else _age(r["age"], sex).split(" de ", 1)[1]
    who = f"{name(d)}, {'âgée' if sex == 'F' else 'âgé'} de {years}"
    if r["age"] >= 14:
        who += f", {d.get('job', 'cultivateur')}"
    if r.get("birthplace"):
        who += f", né{'e' if sex == 'F' else ''} à {r['birthplace']}"
    if r.get("parents"):
        who += f", {'fille' if sex == 'F' else 'fils'} de {r['parents'][0]} et de {r['parents'][1]}"
    if r.get("spouse"):
        who += f", {'épouse' if sex == 'F' else 'époux'} de {name(r['spouse'])}"
    return (f"{when}, à trois heures du soir, {mayor}, ont comparu deux voisins de la défunte, majeurs, "
            f"lesquels nous ont déclaré que {who}, est {'décédée' if sex == 'F' else 'décédé'} ce jour à une heure "
            f"du matin en sa demeure {r['village']}, et ont les déclarants signé avec nous après lecture."
            ).replace("voisins de la défunte", "voisins du défunt" if sex == "M" else "voisins de la défunte")


def record_text(commune, kind, r):
    if commune in HAND:
        return _hand_text(commune, kind, r)
    when = date_words(r["date"]).capitalize()
    mayor = f"devant nous, maire et officier de l'état civil de la commune de {commune}"
    if kind == "N":
        f, m, c = r["father"], r["mother"], r["child"]
        sex = "masculin" if c["sex"] == "M" else "féminin"
        return (f"{when}, à dix heures du matin, {mayor}, a comparu {name(f)}, {f.get('job', 'cultivateur')}, "
                f"demeurant {r['village']}, lequel nous a présenté un enfant du sexe {sex}, né ce jour "
                f"en sa demeure, de lui déclarant et de {name(m)}, son épouse, et auquel il a déclaré donner le prénom "
                f"de {c['given']}. En présence de deux témoins qui ont signé avec nous.")
    if kind == "M":
        g, b = r["groom"], r["bride"]
        return (f"{when}, à onze heures du matin, {mayor}, ont comparu {name(g)}, {g.get('job', 'cultivateur')}, "
                f"fils de {r['groom_parents'][0]} et de {r['groom_parents'][1]}, d'une part, et {name(b)}, "
                f"{b.get('job', 'ménagère')}, fille de {r['bride_parents'][0]} et de {r['bride_parents'][1]}, "
                f"d'autre part, lesquels nous ont requis de procéder à la célébration de leur mariage. Nous avons "
                f"prononcé au nom de la loi qu'ils sont unis par le mariage.")
    d = r["dead"]
    age = "âgé" if d["sex"] == "M" else "âgée"
    years = "moins d'un an" if r["age"] == 0 else f"{words(r['age'])} an" + ("s" if r["age"] > 1 else "")
    who = f"{name(d)}, {age} de {years}"
    if r.get("father"):
        who += f", fille de {name(r['father'])} et de {name(r['mother'])}" if d["sex"] == "F" else \
            f", fils de {name(r['father'])} et de {name(r['mother'])}"
    if r.get("spouse"):
        who += f", {'épouse' if d['sex'] == 'F' else 'époux'} de {name(r['spouse'])}"
    return (f"{when}, à deux heures du soir, {mayor}, ont comparu deux voisins, lesquels nous ont déclaré que "
            f"{who}, est {'décédée' if d['sex'] == 'F' else 'décédé'} ce jour en sa demeure {r['village']}.")


def margin(kind, r):
    p = {"N": r.get("child"), "M": r.get("groom"), "D": r.get("dead")}[kind]
    head = f"N° {r['number']}"
    if kind == "M":
        return [head, p["surname"].upper(), "et", r["bride"]["surname"].upper()]
    return [head, p["surname"].upper(), p["given"]]


# --- Images of the views -----------------------------------------------------------------------------

FONTS = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Italic.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSerif-Italic.ttf",
    "/System/Library/Fonts/Supplemental/Times New Roman Italic.ttf",
    "C:/Windows/Fonts/timesi.ttf",
]
FONTS_BOLD = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSerif-Bold.ttf",
    "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
    "C:/Windows/Fonts/timesbd.ttf",
]


def _font(candidates, size):
    """The first serif font found, else Pillow's own: the text stays the same, only its look changes."""
    from PIL import ImageFont

    for path in candidates:
        try:
            return ImageFont.truetype(path, size)
        except OSError:
            continue
    return ImageFont.load_default(size)


def view_image(commune, kind, decade, view):
    """JPEG bytes of a view: the cover, or a page of records."""
    from PIL import Image, ImageDraw, ImageFilter

    if commune in HAND and view > 1:
        return _hand_image(commune, kind, decade, view)

    w, h = 1500, 2100
    rng = random.Random(f"{SEED}-img-{commune}-{kind}-{decade}-{view}")
    img = Image.new("RGB", (w, h), (236, 226, 200))
    px = img.load()
    for _ in range(9000):
        x, y = rng.randrange(w), rng.randrange(h)
        c = rng.randrange(200, 230)
        px[x, y] = (c, c - 10, c - 35)
    d = ImageDraw.Draw(img)
    ink = (52, 40, 30)
    font = _font(FONTS, 30)
    small = _font(FONTS, 26)
    bold = _font(FONTS_BOLD, 54)
    if view == 1:
        d.text((w // 2, 700), f"Commune de {commune}", font=bold, fill=ink, anchor="mm")
        d.text((w // 2, 820), f"Registre des {KINDS[kind].lower()}", font=bold, fill=ink, anchor="mm")
        d.text((w // 2, 940), f"{decade} – {decade + 9}", font=bold, fill=ink, anchor="mm")
        return _jpeg(img)
    records = [r for r in register(commune, kind, decade) if r["view"] == view]
    d.line([(260, 80), (260, h - 80)], fill=ink, width=2)
    y = 110
    for r in records:
        for i, line in enumerate(margin(kind, r)):
            d.text((40, y + i * 38), line, font=small, fill=ink)
        for line in _wrap(record_text(commune, kind, r), font, w - 330, d):
            d.text((290, y), line, font=font, fill=ink)
            y += 42
        y += 60
    img = img.filter(ImageFilter.GaussianBlur(0.6))
    return _jpeg(img)


def _wrap(text, font, width, draw):
    lines, line = [], ""
    for word in text.split():
        trial = f"{line} {word}".strip()
        if draw.textlength(trial, font=font) > width and line:
            lines.append(line)
            line = word
        else:
            line = trial
    if line:
        lines.append(line)
    return lines


def _jpeg(img):
    out = io.BytesIO()
    img.save(out, "JPEG", quality=82)
    return out.getvalue()


# --- Handwritten views ---------------------------------------------------------------------------------

FONT_DIR = __import__("pathlib").Path(__file__).parent / "fonts"
# One clerk per decade: a size and a hand (SIL Open Font License script fonts, see fonts/).
CLERKS = {1860: ("PinyonScript-Regular.ttf", 40), 1870: ("Italianno-Regular.ttf", 50),
          1880: ("HerrVonMuellerhoff-Regular.ttf", 50)}


def _hand_page(commune, kind, decade, view, rng):
    """The page's text drawn word by word, as a clerk writes: the line wanders, the pen dries and is
    dipped again, the size changes a little. Returns a greyscale ink layer (255 = ink)."""
    from PIL import Image, ImageDraw, ImageFont

    w, h = 1500, 2100
    file, size = CLERKS[decade]
    fonts = {s: ImageFont.truetype(str(FONT_DIR / file), s) for s in range(size - 3, size + 4)}
    margin_font = ImageFont.truetype(str(FONT_DIR / file), size + 4)
    ink = Image.new("L", (w, h), 0)
    d = ImageDraw.Draw(ink)
    records = [r for r in register(commune, kind, decade) if r["view"] == view]
    y = 120
    line_h = int(size * 1.15)
    for r in records:
        for i, line in enumerate(margin(kind, r)):
            d.text((40 + rng.randrange(-6, 7), y + i * line_h), line, font=margin_font,
                   fill=rng.randrange(150, 230))
        x, drift, dip = 300, 0.0, 1.0
        for word in record_text(commune, kind, r).split():
            f = fonts[max(size - 3, min(size + 3, size + rng.randrange(-2, 3)))]
            wlen = d.textlength(word + " ", font=f)
            if x + wlen > w - 50:
                x, y, drift = 300 + rng.randrange(-8, 9), y + line_h, 0.0
            drift += rng.uniform(-0.9, 0.9)
            drift = max(-6.0, min(6.0, drift))
            dip = 1.0 if rng.random() < 0.08 else max(0.45, dip - rng.uniform(0.0, 0.05))
            d.text((x, y + drift), word, font=f, fill=int(255 * dip))
            x += wlen + rng.randrange(-3, 6)
        y += line_h + 70
    return ink


def _hand_image(commune, kind, decade, view):
    from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageOps

    w, h = 1500, 2100
    rng = random.Random(f"{SEED}-hand-{commune}-{kind}-{decade}-{view}")
    paper = Image.new("RGB", (w, h), (226, 212, 180))
    # Uneven paper: large soft blotches, then the grain.
    blot = Image.new("L", (w, h), 0)
    bd = ImageDraw.Draw(blot)
    for _ in range(14):
        x, y, rx, ry = rng.randrange(w), rng.randrange(h), rng.randrange(60, 260), rng.randrange(40, 200)
        bd.ellipse([x - rx, y - ry, x + rx, y + ry], fill=rng.randrange(18, 45))
    blot = blot.filter(ImageFilter.GaussianBlur(40))
    paper = Image.composite(Image.new("RGB", (w, h), (176, 150, 108)), paper, blot)
    px = paper.load()
    for _ in range(26000):
        x, y = rng.randrange(w), rng.randrange(h)
        c = rng.randrange(170, 225)
        px[x, y] = (c, c - 14, c - 45)
    # The other side of the leaf shows through, mirrored and faint.
    other = view + 1 if view + 1 <= views(commune, kind, decade) else view - 1
    if other > 1:
        back = ImageOps.mirror(_hand_page(commune, kind, decade, other, random.Random(f"back-{view}")))
        back = back.filter(ImageFilter.GaussianBlur(2.2)).point(lambda v: v * 0.22)
        paper = Image.composite(Image.new("RGB", (w, h), (120, 100, 75)), paper, back)
    ink = _hand_page(commune, kind, decade, view, rng)
    ink = ink.filter(ImageFilter.GaussianBlur(0.7))
    # Iron-gall ink, browned with age.
    paper = Image.composite(Image.new("RGB", (w, h), (70, 45, 25)), paper, ink)
    d = ImageDraw.Draw(paper)
    d.line([(270, 80), (262, h - 80)], fill=(110, 85, 60), width=2)
    # A slightly crooked scan.
    paper = paper.rotate(rng.uniform(-0.8, 0.8), resample=Image.BICUBIC, fillcolor=(40, 38, 36))
    return _jpeg_q(paper, 72)


def _jpeg_q(img, quality):
    out = io.BytesIO()
    img.save(out, "JPEG", quality=quality)
    return out.getvalue()
