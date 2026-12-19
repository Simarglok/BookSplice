# BookSplice MCP server

BookSplice includes an [MCP](https://modelcontextprotocol.io) server, so an AI agent such as Claude Code, Codex or Claude Desktop can sort out an audiobook library. The agent finds books in a folder tree, reads their parts and looks up the edition in Audible and MusicBrainz. It then fixes titles, credits and chapter names, picks a cover and builds one verified M4B per book. The server runs the same code as the BookSplice window.

The server is part of the desktop app and runs over stdio:

| System | Command |
| --- | --- |
| macOS | `/Applications/BookSplice Beta.app/Contents/MacOS/BookSplice --mcp` |
| Windows | `C:\path\to\BookSplice-Beta\BookSplice.exe --mcp` |

## Connect an agent

**Claude Code**

```sh
claude mcp add booksplice -- "/Applications/BookSplice Beta.app/Contents/MacOS/BookSplice" --mcp
```

**Codex CLI** (`~/.codex/config.toml`)

```toml
[mcp_servers.booksplice]
command = "/Applications/BookSplice Beta.app/Contents/MacOS/BookSplice"
args = ["--mcp"]
```

**Claude Desktop** (Settings → Developer → Edit Config)

```json
{
  "mcpServers": {
    "booksplice": {
      "command": "/Applications/BookSplice Beta.app/Contents/MacOS/BookSplice",
      "args": ["--mcp"]
    }
  }
}
```

Then ask, for example: *“Go through ~/Audiobooks/Incoming. For each book find the edition, fix the title, author, narrator and chapter titles, add a cover and build an M4B into ~/Audiobooks/Library. Show me anything uncertain before building.”*

## Tools

| Tool | What it does |
| --- | --- |
| `scan_library` | Finds books in a folder tree: each folder with audio files. Disc folders such as CD 1 and CD 2 are merged into their book. Reads only names and sizes, and reports existing .m4b files; `already_m4b` marks folders that hold only finished books. |
| `open_book` | Reads files or folders as one book: tags, durations, embedded chapters and cover. Returns a `book_id` and the chapter list with ids. |
| `get_book` | Shows the current metadata, chapters, cover and build state. |
| `find_metadata` | Looks up the edition in Audible, by ASIN or by title, author and runtime, then in MusicBrainz. Matches chapter titles by duration. Returns suggestions only; `musicbrainz_busy` means MusicBrainz did not answer, so try again later. |
| `update_book` | Sets the title, author, narrator, chapter titles by id and the cover, from a local file or an Open Library id. Every value is checked before anything changes. |
| `find_covers` | Searches Open Library for covers. |
| `build_m4b` | Builds and verifies an M4B in the background. |
| `build_status`, `cancel_build`, `close_book` | Follow, stop or forget a build or a book. |

Suggestions have a `confidence` value:
- `duration_match`: the chapter durations agree with the edition.
- `order_only`: the titles were matched by position only. Check these against the audio.
- `edition_fields`: the book fields come from the matched edition.

## Safety

- Source files are only read. The server never moves, renames or deletes them.
- `build_m4b` writes a new file and refuses to overwrite an existing one.
- The server sends data only for metadata and cover searches:
  - `find_metadata` sends the title, author and runtime to Audible, the ASIN to api.audnex.us, and the title to MusicBrainz.
  - `find_covers` sends the query to Open Library.
- Audio never leaves the computer.
- Agents can move or delete files with their own tools. Tell yours to ask before doing that.
