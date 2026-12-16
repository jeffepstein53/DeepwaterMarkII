# Notes

The Notes tab holds your own notes, written block by block: paragraphs styled and formatted as in Apple Notes (headings, lists, checklists, bold, highlights, links) and drawings made with the mouse, a pen or a finger. Everything stays on this computer, in Deepwater's data folder, and the daily backup copies it with the rest.

## Folders

On a wide window the notes take three columns, as in Apple Notes: the folders, the list of notes, the note. On a narrower one the folders take the list's place (**‹** above the list goes to them), and on a phone each takes the whole width in turn.

- **All notes** shows every note. **+ FOLDER** makes a folder and lets you name it; **⋯** beside a folder (or a right click) offers **New folder inside**, **Rename** and **Delete the folder**. A deleted folder takes the folders in it along, and its notes go to Recently Deleted (a second click confirms, saying how many).
- **Recently Deleted** appears once a note is deleted: the notes stay there for 30 days, each saying how many days it has left, then go for good. Open one to read it (it cannot be changed there): **RESTORE** puts it back in its folder (at the top when its folder is gone), **DELETE NOW** deletes it for good. **EMPTY** deletes them all for good (a second click confirms).
- **TAGS** lists every #tag of your notes. A click shows the notes with that tag; click more tags to see the notes that have all of them, and click a tag again to take it away.

## The list

- The **search** field finds the notes with every word you type, in their title or text, accents and capitals ignored; the words found show under each note. In Recently Deleted it searches the deleted notes. **Esc** or **✕** clears it.
- **Pinned** notes come first. The others are grouped by date: Today, Yesterday, Previous 7 days, Previous 30 days, then by month, and by year before this one. **↕** sorts by date edited (the default), date created, or title.
- Each note shows its title, its date (the time today, the day in the past week) and its first line of text; outside a folder, the folder it is in.
- **⋯** beside a note (or a right click) offers **Pin** or **Unpin**, **Move to…** (a folder, or Notes with no folder) and **Delete**, which sends it to Recently Deleted. The same menu offers **Lock note** (or **Remove lock**) and, on a computer, **Export as Markdown…**, **Export as PDF…** and **Print…**. A locked note shows a 🔒 and "Locked" instead of its first line. The same menu is under **⋯** in the bar above an open note. With the mouse, drag a note onto a folder to move it there, onto All notes to take it out of its folder, or onto Recently Deleted to delete it.
- **+ NEW NOTE** starts a note in the folder shown and puts the caret in its title; among the notes of some tags, the new note starts with those tags. The note you had open, and the folder or tags shown, are open again next time.

## Writing

A note is a title and blocks under it. Each note is saved half a second after a change; the bar above it says when it was last edited.

- **Enter** makes a new paragraph under the one you are in (the text after the caret goes with it); **Shift+Enter** goes to a new line in the same paragraph.
- **Backspace** at the start of a paragraph first turns a heading, list item or quote back into body text, then takes away its indent, then joins it to the paragraph above; an empty paragraph goes away, the first one too when others follow.
- **↑** at the start of a paragraph and **↓** at its end go to the paragraph above or below; **Enter** in the title goes to the first paragraph.
- **/** typed in an empty paragraph lists the kinds of block (text, headings, lists, checklist, quote, monospaced, drawing) to turn it into; keep typing to narrow the list ("/he" for Heading), pick one with the mouse or with ↑ ↓ and **Enter**; **Esc** closes the list.
- **⌘Z** takes back the last change (typing goes back a burst at a time), **⌘⇧Z** puts it back (Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y on Windows and Linux).
- A click under the last block writes a new paragraph.
- A word starting with **#** is a tag (#risk, #eurusd): it shows in colour, and **⌘-click** (Ctrl-click) on it shows the notes with that tag.

## Styles

As in Apple Notes, each paragraph has a style: **Title**, **Heading**, **Subheading**, body **Text**, **Monospaced** (code, figures in columns), **Quote**, an item of a **bulleted**, **dashed** or **numbered list**, or of a **checklist**. Change it with **Aa** in the bar above the note (on a phone, the way to do it without a keyboard), with **/**, with **⋮⋮ › Turn into**, or with the keys:

| Style | Keys (Ctrl instead of ⌘ on Windows and Linux) | Typed at the start of a paragraph |
|---|---|---|
| Title / Heading / Subheading | ⌘⇧T / ⌘⇧H / ⌘⇧J | `# ` / `## ` / `### ` |
| Body text | ⌘⇧B | |
| Monospaced | ⌘⇧M | ` ``` ` |
| Bulleted / dashed / numbered list | ⌘⇧7 / ⌘⇧8 / ⌘⇧9 | `* ` / `- ` / `1. ` |
| Checklist | ⌘⇧L (or ☑ in the bar) | `[] ` |
| Quote | | `> ` |

- **Tab** and **Shift+Tab** indent a paragraph and take the indent away (six levels); a numbered list counts each level apart.
- In a list, **Enter** makes the next item, and **Enter** on an empty item leaves the list (one level up first when it is indented). After a heading, **Enter** goes back to body text. In a monospaced block, **Enter** goes to a new line, and **Enter** on its empty last line leaves it.
- A checklist item is ticked with a click on its circle, or **⌘⇧U**. A ticked item moves under the items not yet ticked. **⋮⋮** on an item offers **Untick all**, **Delete the ticked items**, and **Ticked items go to the bottom**, which turns that move on or off.
- A heading folds: the chevron beside it (on hover) hides everything under it down to the next heading as large or larger, and **…** after the heading says that something is hidden. A folded heading moves with its section.

## Formatting

Select text: a bar above it gives **B** bold (⌘B), *I* italic (⌘I), U underline (⌘U), S strikethrough (⌘⇧X), five highlight colours (⌀ takes the highlight away) and 🔗 a link (⌘K). The same keys pressed with nothing selected apply to what you type next.

- **⌘K** asks for the address of the link; a bare "example.com" becomes https://example.com. With the caret in a link, a bar under it shows the address with **OPEN**, **EDIT** and **REMOVE**; **⌘-click** (Ctrl-click) opens a link at once. Typing just after a link does not make the link longer.
- A link pasted on selected text makes it a link.
- A paste from a web page, a document or another note keeps its headings, lists, quotes, bold, italic, underline, strikethrough and links, and drops the rest (fonts, colours, pictures). Lines of plain text pasted in a list become items of that list.

## Blocks

Beside a block, when the pointer is over it (always on a touch device), **+** adds a block under it (any style, or a drawing), and **⋮⋮** moves it: drag it up or down (a line shows where it goes), or click it for **Move up**, **Move down**, **Turn into** and **Delete**. A drawing also has **✕ DELETE** at the end of its tools. After a block is deleted, **UNDO** at the bottom of the note puts it back where it was for 8 seconds (an empty paragraph goes without one).

## Tables

**/table**, **+ › Table** or **▦** in the bar above the note adds a table of three rows and three columns. Each cell is formatted text, as a paragraph (bold, italic, highlights, links).

- **Tab** goes to the next cell, **Shift+Tab** to the one before; **Tab** in the last cell adds a row. **Enter** makes a new line in the cell. **↑** at the start of a cell and **↓** at its end go to the cell above or below, and out of the table at its top and bottom.
- With the caret in the table, a bar over it offers **ROW ▾** (add a row above or below, move it up or down, delete it), **COLUMN ▾** (the same for columns), **HEADER** (the first row in bold, on a shaded background) and **✕ DELETE**. They act on the cell the caret is in.
- What you paste in a cell stays in the cell, its paragraphs as lines.

## Pictures and PDFs

A note can hold pictures (PNG, JPEG, GIF, WebP) and PDFs, 25 MB each at most. Attach them with **/image**, **+ › Image or PDF** or **▣** in the bar (a file dialog opens; pick several at once if you like), paste them, or drop them on the note from Finder or Explorer: a line shows where they will go. A picture pasted or attached with the caret in a paragraph cuts the paragraph there.

- A picture shows at its own size, as wide as the note at most. Drag the round handle at its bottom right corner to make it larger or smaller; a click shows it whole over the window (**Esc** closes it).
- A PDF shows as a card with its first page, its name and size. A click reads it in Deepwater, every page; **↗** opens it in your system's viewer (on a computer).
- **✕** on a picture or a PDF deletes it (**UNDO** puts it back for 8 seconds). The files are kept in Deepwater's data folder, with the note, and go with it when it is deleted for good.

## Screen captures

On a computer, **⌘⇧S** (Ctrl+Shift+S on Windows and Linux) takes a picture of part of the page you are on and adds it at the end of the last note you opened, as a picture you can resize like any other. The side drawer slides in on that note with the caret under the picture, ready for your comment, and a message names the note. If that note is in Recently Deleted or locked, or you never opened one, a new note is made, named after the page.

- **⌘⇧A** (Ctrl+Shift+A) chooses what to capture. The window dims and the zone under the pointer is framed and named, as when you share a window in a video call: the charts, tables and panels of the page, and on some pages (AI › ML's results, Global › Overview, Economy › Rates, the widgets of your own tabs) their named parts. **↑** / **↓** or the wheel go to the larger or smaller zone around the pointer. A click captures that zone; **Shift+click** adds zones (a number shows their order) and a click or **Enter** captures them all; dragging draws a free rectangle (with Shift, it is added to the others). **Esc** cancels.
- Several zones make one picture: the zones only, in the order they have on the page, side by side when they were side by side, with a small gap; what lies between them is left out.
- The choice is kept for each sub-tab, across launches: from then on **⌘⇧S** captures the same zones at once. If one of them is no longer there (a panel closed, another run shown), the picker opens again. A free rectangle keeps its place relative to the page as the window changes size.
- The picture is exactly what the screen shows, at the screen's resolution: charts, the globe and text as drawn. A zone partly scrolled out of sight is scrolled into view for the picture, then put back. The side drawer is out of the way while capturing. In the split view, the zones are those of the framed half.
- Both keys can be changed in [Options › Keymap](help:start#keymap). There are no screen captures on a phone or a tablet.

## Links between notes

Type **>>** to link to another note: the notes are listed, the most recently edited first, and what you type next narrows the list to the titles that have it. **↑ ↓** and **Enter** (or a click) write a link with the note's title; when no note has the title you typed, **+ New note "…"** makes one, in the same folder, and links to it. **Esc** closes the list and leaves what you typed.

- A click on a link to a note opens that note. With the caret in it, the bar under it says which note it goes to, with **OPEN**, **EDIT** and **REMOVE**.
- When a linked note is renamed, the link's text follows the next time the note with the link is opened. A link to a note deleted for good is struck through.

## Find in the note

**⌘F** (Ctrl+F) or **⌕** in the bar finds text in the note, in its paragraphs and tables, capitals and accents ignored ("ete" finds "Été"); selected text is looked for at once. Every place found is highlighted and the bar counts them: **Enter** or **⌘G** goes to the next, **Shift+Enter** or **⌘⇧G** to the one before, and a folded section with one in it opens. **⇄** (or **⌘⌥F**) shows **Replace with**: **REPLACE** changes the place shown, **ALL** changes them all at once (one **⌘Z** takes them all back). **Esc** closes the bar and leaves the caret on the place shown.

## Math

As in Apple Notes, a line that ends with **=** shows its result just after it, in grey: "12 * 3 =" shows 36. It works in every line of the note: paragraphs, monospaced blocks and table cells. The result is not part of your text until you take it: **Tab** at the end of the line, or a click on the result, writes it in (in a table, **Tab** elsewhere still goes to the next cell). Results follow your changes as you type.

- **Variables:** a line "name = value" ("rate = 4.5%", "price = 1,200", "total = price * 3") defines a name you can use on the lines under it, anywhere below in the note; a later line with the same name changes it from there on. "total = price * 3 =" defines it and shows its value. The note is read in order: paragraphs from top to bottom, and a table's cells row by row, left to right, so a name defined in a cell is known in the cells after it and in the paragraphs under the table.
- **What it knows:** + − × ÷ (or * and /), ^ (powers), parentheses, % ("200 + 10%" is 220, "200 * 10%" is 20), ° for degrees ("sin(30°)"), ! (factorial), √, the constants π (or pi) and e, and the functions sqrt, ln, log (log(x, base) too), sin, cos, tan (in radians), asin, acos, atan, exp, abs, round (round(x, 2) for two decimals), floor, ceil, min, max and avg. "2x" and "3(1 + 2)" are multiplications. A $, €, £ or ¥ is read past, and comes back in the result when the line uses only that one.
- **Numbers** are written as everywhere in Deepwater, whatever the language: "1,234.5", with a point for decimals. A comma followed by exactly three digits groups thousands; any other comma separates the values of a function ("max(1, 2)"). Results are written the same way, rounded to 12 significant digits.
- A line of words ending with "=" shows nothing.

## Drawing

A drawing block is a sheet with a dotted grid. Its toolbar holds the pen's five colours and three widths (the same pen for every drawing), **ERASER**, which takes away each stroke it touches, **↶**, which takes back the last change (also ⌘Z, Ctrl+Z on Windows and Linux, once you have drawn), and **CLEAR**, which empties the sheet (↶ brings it back). The bar under the sheet changes its height when you drag it.

A drawing keeps its shape whatever the width of the window: on a phone it is the same drawing, smaller. On a touch device a finger scrolls the note until you tap **✎ DRAW**; the finger then draws, until **DONE**.

**Shapes, as in Apple Notes:** hold the pen still for half a second at the end of a stroke, and a rough line, arrow, rectangle, triangle, circle or ellipse becomes a clean one (a line then still follows the pen until you lift it). With **SHAPES** on, every stroke that looks like one of them is made clean when you lift the pen. A clean shape is an ordinary stroke: the eraser, the lasso and ↶ treat it as any other.

**RULER** puts a straightedge over the drawing: drag it to move it, turn it by its round knob, or with two fingers on a touch screen; its angle shows in its middle, and 0°, 15°, 30°, 45°… catch as it turns. A stroke started against its edge is a straight line along it. **LASSO** selects strokes: draw a loop around them (or tap one), then drag inside the dashed box to move them, pick a colour or a width to change theirs, **⧉** (⌘D) to duplicate them, **⌫** to remove them; **⌘A** on the drawing selects every stroke, **Esc** none. ↶ takes back each of these changes.

## Locked notes

As in Apple Notes, a note can be locked with a password: **⋯ › Lock note**. One password locks all your locked notes.

- The first time, Deepwater asks you to choose the password (typed twice) and a hint. **If you forget the password, your locked notes cannot be opened: nobody, not even Deepwater, can recover it.** The hint cannot be the password.
- A locked note's text, tables, drawings and attached pictures and PDFs are encrypted on this computer (Argon2id and XChaCha20-Poly1305); the password itself is never saved. Its title, dates, pin and folder are not encrypted: the list shows its title with a 🔒, and no line of its text. The search and the #tags do not look inside locked notes.
- Opening a locked note shows a lock in its place, in the Notes tab and in the side drawer. Type the password and press **OK**: every locked note opens, until you lock them again, Deepwater quits, or 15 minutes go by without using one. After three wrong passwords, the hint shows under the field.
- An open locked note says so in a bar above it; **LOCK NOW** there, or **🔓 › Lock now** above the list, locks every locked note at once. What you write in an open locked note is saved encrypted.
- **⋯ › Remove lock** takes the lock away (the password is asked first when the notes are locked): the note is saved unencrypted again.
- **🔓 / 🔒 › Change the password…** above the list asks for the old password, then the new one and a new hint. Every locked note is encrypted again with the new password.
- An attached PDF of a locked note opens in the note only, never in another app (no unencrypted copy is written).

## Export and print

On a computer, **⋯** beside a note offers:

- **Export as Markdown…**: the note as a Markdown file (.md), with its styles, lists, checklists, bold, italic, links and tables. A note with pictures or drawings is saved as a folder holding the .md and its pictures (drawings as SVG files); a note with none is the .md alone. Choose the place and name in the dialog.
- **Export as PDF…**: the note laid out clean, black on white, with its tables, pictures and drawings, saved as a PDF file with pages. Choose the place and name in the dialog; Deepwater writes the PDF there itself, with no print dialog. The paper is the system's: your Mac's default paper size, your region's on Windows (A4, or Letter in the US and Canada), your language's on Linux; margins of 15 mm.
- **Print…**: the same layout in the system's print dialog, to print it on paper (or to save a PDF from there).

A locked note is exported or printed once the notes are open (the password is asked first). The exported files are not encrypted.

## In the side drawer

With **Options › General › SIDE DRAWER** on, a **NOTES** handle sticks out of the edge of the window on every page. A click on it slides your notes in over the page, on the last note you had open, ready to write; a second click (or Esc) slides them out. The handle stays at the edge of the window, open or closed: the notes slide in under it. The notes are the same as in this tab: a change made in one place shows in the other. Drag the drawer's inner edge to make it wider or narrower. In edit mode (the pencil in the header), grab the handle and drop it near the left or right edge: the drawer snaps to that side.
