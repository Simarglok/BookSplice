# BookSplice MCP server

BookSplice includes an [MCP](https://modelcontextprotocol.io) server, so an AI agent such as Claude Code, Codex or Claude Desktop can sort out an audiobook library. The agent finds books in a folder tree, reads their parts and looks up the edition in Audible, MusicBrainz and, for Russian books, LitRes. It then fixes titles, credits and chapter names, picks a cover and builds one verified M4B per book. It can also tidy an ebook library: find EPUB, FB2, MOBI and AZW3 books with missing details, look them up in catalogs and save corrected EPUB copies. The server runs the same code as the BookSplice window.

The server is part of the desktop app and runs over stdio:

| System | Command |
| --- | --- |
| macOS | `/Applications/BookSplice.app/Contents/MacOS/BookSplice --mcp` |
| Windows | `C:\path\to\BookSplice-Windows\BookSplice.exe --mcp` |

## Connect an agent

**Claude Code**

```sh
claude mcp add booksplice -- "/Applications/BookSplice.app/Contents/MacOS/BookSplice" --mcp
```

**Codex CLI** (`~/.codex/config.toml`)

```toml
[mcp_servers.booksplice]
command = "/Applications/BookSplice.app/Contents/MacOS/BookSplice"
args = ["--mcp"]
```

**Claude Desktop** (Settings → Developer → Edit Config)

```json
{
  "mcpServers": {
    "booksplice": {
      "command": "/Applications/BookSplice.app/Contents/MacOS/BookSplice",
      "args": ["--mcp"]
    }
  }
}
```

Then ask, for example: *“Go through ~/Audiobooks/Incoming. For each book find the edition, fix the title, author, narrator and chapter titles, add a cover and build an M4B into ~/Audiobooks/Library. Show me anything uncertain before building.”*

Or: *“Scan ~/Books for ebooks without a cover or author. For each one, find the details and save a fixed copy into ~/Books/Fixed. Show me the changes first.”*

## Tools

| Tool | What it does |
| --- | --- |
| `scan_library` | Finds books in a folder tree: each folder with audio files. Disc folders such as CD 1 and CD 2 are merged into their book. Reads only names and sizes. Folders are relative to `root`, which `open_book` accepts too; `finished` marks folders that hold only M4B files. |
| `open_book` | Reads files or folders as one book: tags, durations, embedded chapters and cover. Returns a `book_id` and a summary: how many chapters, how many are only numbered, the first and last titles. Audible AAX/AAXC and FairPlay-protected files are skipped as DRM. |
| `get_book` | Shows the current metadata, cover and build state. `include: ["chapters"]` lists every chapter with its id, `"files"` every source file, `"description"` the whole description. |
| `find_metadata` | Looks up the edition in Audible, by ASIN or by title, author and runtime, then in MusicBrainz. Matches chapter titles by duration. For Russian books it also looks in LitRes: the audiobook with the same runtime gives the credits, series, ISBN, description and cover, and the contents of its ebook give chapter titles, checked against the chapter lengths. Changes nothing. Returns the fields, a count and a sample of the chapter titles, and in `searched` what every catalog answered. When one file holds several chapters, its title has all their names. `include` shows all titles, the whole description or the contents list from LitRes, without a new search. |
| `update_book` | Takes suggestions of the last `find_metadata` by name: `apply: ["fields", "cover", "duration_match"]`, without those in `skip`. Or sets the title, author, narrator, series and number, description, publisher, date, language, ISBN, ASIN, copyright, chapter titles by id and the cover, from a local file, an Open Library id or a `cover_url` from `find_metadata`. Every value is checked before anything changes. Returns only what changed. |
| `find_covers` | Searches Open Library for covers. The app itself also searches Apple Books and LitRes. |
| `build_m4b` | Builds and verifies an M4B in the background. |
| `save_tags` | Saves a checked copy of a finished M4B with new title, credits, details and cover, without building it again. Audio and chapters are copied as they are. For new chapter titles use `build_m4b`. |
| `build_status` | Shows the progress. `wait_seconds` (up to 50) answers when the build ends. When it is done, `saved` has the length, chapters and cover read from the new file. |
| `cancel_build`, `close_book` | Stop a build or forget a book. |
| `check_m4b` | Checks finished files or a whole folder: unreadable files, no cover, author or chapters, chapters that are only numbered. With `compare_with` also against the source: length, number of chapters, lost details, books without a result. Files that are only in iCloud are not downloaded. |

### Ebooks

| Tool | What it does |
| --- | --- |
| `scan_ebooks` | Finds EPUB, KEPUB, FB2, FB2.ZIP, FB3, CBZ and Kindle files (MOBI, AZW3, AZW, KFX) in a folder tree and reads their metadata. TXT, RTF, HTML, DOCX and ODT files are not scanned, because most of them are not books; open them one by one. Lists problems per book: no title, no author, invalid ISBN, no cover, not EPUB. Books with DRM are reported as errors. |
| `convert_ebooks` | Converts every FB2, FB2.ZIP, FB3, MOBI, AZW3, AZW and KFX without DRM, DOCX, ODT, RTF, TXT and CBZ file in the given folders and files to EPUB 3. HTML files are converted only when given by path, because a saved site has hundreds of them. Each EPUB goes next to its book (`name.epub`) or under `output_dir` with the same subfolders. Existing files are never overwritten: a book whose EPUB name is taken is skipped, so a second call continues where the first stopped. Every new EPUB is checked. Works through `limit` books per call (100 by default); `next_start` gives the rest. Text files under 16 KB inside folders are taken as notes and skipped. |
| `open_ebook` | Reads one book for editing. Other formats are converted to EPUB in memory: FB2, FB3, MOBI, AZW3 and KFX without DRM, DOCX, ODT, RTF, TXT, HTML and CBZ. An HTML book is one file; pictures are kept when they are embedded in it. Downloads from the Archive of Our Own keep their author, series, tags and summary. Returns an `ebook_id`, the metadata and the table of contents; an entry that is only a number comes with a better title to use, from the text or like "Chapter 1". |
| `get_ebook` | Shows the current metadata, cover, warnings and what has changed. Warnings include a quick check of the book: XML errors, files the book lists but lacks, broken links, no table of contents, no cover. |
| `find_ebook_details` | Looks the book up in Open Library, with the series from Audible, and, for Russian books, in LitRes and FantLab. Returns details found in each catalog, with a `cover_url` when the catalog has a cover, and the fields that would fill a gap or fix an invalid ISBN. Changes nothing. |
| `update_ebook` | Sets the title, authors, series and number, language, publisher, date, ISBN, genres, description, contents titles (`toc`) and cover (from a local image, a `cover_url` from `find_ebook_details`, or restores the original). Every value is checked before anything changes. |
| `save_ebook` | Writes a new, verified EPUB to an absolute path. |
| `close_ebook` | Forgets an open ebook. |

Suggestions have a confidence. Its name is what `apply` takes:
- `duration_match`: the chapter durations agree with the edition.
- `text_length`: the titles come from the contents of the LitRes ebook, and the lengths of its chapters follow the lengths of the audio. Check a few against the audio.
- `order_only`: the titles were matched by position only. Check these against the audio.
- `fields` and `cover`: the book fields and the cover of the matched edition.

### Short answers

Answers hold what an agent needs for the next step. Chapter lists, file lists and long descriptions come only when they are named in `include`, and `apply` takes values that the server already has. A book with 76 chapters needs about 3,000 characters from `open_book` to `update_book`, instead of about 50,000 before 0.5.1 Beta 4.

## Safety

- Source files are only read. The server never moves, renames or deletes them.
- `build_m4b`, `save_tags`, `save_ebook` and `convert_ebooks` write new files and refuse to overwrite an existing one, including the source book.
- The server sends data only for metadata and cover searches:
  - `find_metadata` sends the title, author and runtime to Audible, the ASIN to api.audnex.us, and the title to MusicBrainz. For Russian books the title and author also go to LitRes. `update_book` with a `cover_url` downloads that picture from Audible (Amazon) or LitRes.
  - `find_covers` sends the query to Open Library.
  - `find_ebook_details` sends the title, author and ISBN to Open Library, and for Russian books to LitRes and FantLab (FantLab gets only the title and the author's surname). For books in English, German, French, Spanish and Italian the title and author also go to Audible, for the series. If the contents only number the chapters, the audiobook's ID goes to audnex.us, for chapter names. `update_ebook` with a `cover_url` downloads that picture from Open Library or LitRes.
- Audio and book files never leave the computer.
- Agents can move or delete files with their own tools. Tell yours to ask before doing that.
