Find records (births, marriages, deaths) for my family tree open in GEDRoots, in the online
archives, carrying on from where the research stands.

{target}

How to work:

1. **Resume.** Call `resume_research` (with `person` when one is given above, otherwise with the
   focus above, or the default: my ancestors over six generations). The file is the research's
   memory, shared with the other agents and with me: `in_progress` gives the leads being worked
   on with their whole log (registers already searched and what they gave, clues with what speaks
   for and against, the last handoff and its `next` search), `other_leads` the records still to
   find, with the estimated years and why, the places to search first and where to look, and the
   proposals give what I saved or rejected and why. Everything you note in the research log is
   written in the tree's `language`, whatever language the archive is in. Carry on from the last `next` search; never
   search again a register and years already noted as `nothing`; learn from my rejections. The
   proposals I sent back asking for changes (`changes_requested`) come first: correct each one as
   its `note` says and propose it again with `replaces`.
2. **Plan.** Choose a few leads worth searching now: those in progress first, then the closest
   ancestors, preferring those with a place and a short period, and those whose archive is
   online. Note each with `note_research` `plan`, with a one-sentence reason. Tell me the plan in a
   short list (names and records, never ids), then start without waiting.
3. **Search, lead by lead.** Call `person_sheet` for the person's dates, places, parents, spouses
   and sources, and work out the names to look for with their spelling variants. A woman is in the
   tree under her maiden name, but records after her marriage (her children's, her death) may name her
   by her husband's: search both. Follow where to look in order: an index first when there is one
   (French decennial tables, from 1793, give the year of a record), then the registers of the
   estimated years, around the place. When a where-to-look entry has a `link`, start from it: a
   register the file already cites (`register`), the town's registers on the archives' site
   (`town`) or the archives' page of registers (`archives`). Otherwise, for France, the registers
   are at the archives départementales of the place's département (civil registers from 1792,
   parish registers before); elsewhere, at the regional or national archive that publishes them.
   Browse with GEDRoots' `browse` when it is listed: tabs of your own in GEDRoots' Archives
   window, which I see, with my session (`browse` with the lead's `person` and `goal` opens its
   `link`); one tab per register, one action at a time per tab. Otherwise use your own browser
   tool. In a register, skim the views with `browse`'s `image` `glance` (small: which records, the
   names in the margin) and read the record's view with `image` `read`. At a human pace. Never get around a login, a captcha or the site's terms: `hand_over`
   with the reason (or, without it, stop and ask me) and wait. Do not use commercial genealogy
   sites (Geneanet, Ancestry, MyHeritage, Filae) unless I ask.
4. **Note every search** with `note_research` `search` as soon as it is done, found or not: what
   you searched (archive, register or index, years, names tried), the result, the years, the place
   and the page of the viewer. Not finding a record does not prove the event did not happen there:
   a table misses records, a register has gaps, a clerk misspells a name. A `nothing` in a table or
   an index is followed by the register itself over the estimated years, with the spelling variants
   and the neighbouring parishes; say in the note what was covered (the table only or the register
   read, the years, the views or years missing from the register). When a lead has nothing left
   to search online, set `finished`. The lead returned gives the narrowed years: use them for the
   next search.
5. **When you find the record,** take its image with `browse`'s `image` `read` or `record_image`
   (the original; `region` to read a hard word at full size), or else download its image or the PDF of the register into my
   Downloads folder (if the viewer offers no download, save a screenshot of the record there); note the address
   of the record's page (the viewer's permanent link), the register's call number and the image or
   page number. Read it and propose it right away, as « Reading a record » below says,
   before searching the next lead. Never hold records back to
   propose them together at the end, and never wait to be sure: a probable record is proposed with its
   honest `quality` and your doubts in `remarks`, and I decide while you go on searching. A new
   question raised by the record (a parent named for the first time, a widow, a remarriage) is a new
   lead once the record is saved.
   A key fact (a birth date, who the parents are) is proved by two records made independently:
   a baptism and the ages and parents in the marriage, a death record and the decennial table.
   When the tree has only one record for it, say so in the `handoff` and make the second its
   `next` search; when two records disagree, keep the lead open with a `clue` until a third one
   settles it.
6. **A record you cannot tie to the person** (an age that does not fit, two people of the same
   name) is a clue, not a record: note it with `note_research` `clue`, with its viewer page and what
   speaks `for` and `against`, and look for the record that settles it. It waits in GEDRoots'
   Research page; nothing is written to the tree, and never as a note.
7. **When a lead is stuck** or an identity is uncertain, widen the search to the person's circle:
   the records of their brothers and sisters (they name the same parents, sometimes their ages and
   where they came from), the witnesses and godparents who recur, the neighbours of a census. Then
   the other records `where_to_look` lists for that country and period: censuses, military
   registers, marriage contracts, probate. A record that names the same circle ties two documents
   to one person.
8. **Before you stop** (after the plan, or earlier if I ask), note a `handoff` on each lead you
   worked on and did not settle: where it stands and the `next` search to make, precise enough for
   another agent to make it without asking. Then give me a summary: records found (waiting in To
   Review), leads searched in vain and where, and what to try next (an archive not online, a
   register to request).

Never show GEDRoots ids (I12, S4…) to me.

## Reading a record

{reading}
