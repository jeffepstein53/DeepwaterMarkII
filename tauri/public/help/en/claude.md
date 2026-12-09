# Claude

Deepwater can let your own Claude (Claude Code or Claude Desktop) read what its pages show, so you can ask Claude about the markets, the calendar or the central banks while Deepwater is open. It is read only: Claude can look, never act. This chapter is not a tab of the header: it is reached from the **?**. Claude Code used as a model inside the AI tab's environments is described in the **AI** chapter.

## The Claude window

### Opening it

**⌘M** (Ctrl+M on Windows and Linux; the key can be changed in Options › Keymap, and the Window menu has the item on the Mac) opens a window to talk with Claude over any page. It floats over the page, which stays usable around it: drag its title to move it, its bottom-right corner to resize it; it reopens where you left it. **⌘M** again, or **Esc**, closes it while it has the focus; an answer being written goes on, and the conversation is kept until you clear it with the bin. On a phone it fills the screen.

### What Claude reads

Claude answers from Deepwater's data, read through the same tools as in Claude Desktop (markets, news, calendar, economy, positioning, the page you have open), plus your trading journal. Each tool it calls appears as a **TOOL** line in the conversation. It has no other tool: no web, no files, no orders; at most 24 tool calls a question. Its reasoning, when the model shows one, is folded under **REASONING**.

### Setting up the connection

The gear opens the settings in place of the conversation:

- **Claude Code**: your Claude subscription, through the `claude` program installed on this computer, with your own sign-in. Deepwater keeps no key. The line below says whether it is installed and signed in.
- **API key**: Deepwater calls the Claude API with your own key, created on platform.claude.com and billed per token by Anthropic. The key is kept with the Sources tab's keys and never shown again (**Replace**, **Remove**).

**MODEL** chooses the model (with a key, Opus 5.5 is the recommended one), **EFFORT** how deeply it thinks (more effort: deeper, slower and dearer answers). **CHECK THE CONNECTION** tests the sign-in or the key without asking anything. **WHAT IS SENT** recalls what leaves your computer: your messages and the data Claude's tools read to answer them go to Anthropic.

## Switching it on

### In the AI tab

Open **AI**, then **LLM**, then **INTEGRATION**. The **Deepwater in Claude** panel is on the right. **SWITCH ON** lets Claude read Deepwater's data; it is off until you switch it on, and the line beside it then says how many calls Claude has made since launch. Below, **CLAUDE CODE** and **CLAUDE DESKTOP** each show whether Deepwater is **added**, **not added**, or the program **not installed**, with an **ADD** or **REMOVE** button. A note under the buttons says what to do next.

For Claude Desktop, Deepwater adds its entry to every copy of Claude's configuration file it finds on the computer, and first saves each one next to itself under the same name ending in `.deepwater-backup`. If one of them cannot be read, none is changed, and a message says which. Your other servers and settings stay as they are. Quit Claude Desktop completely and open it again afterwards; Deepwater cannot tell from outside which of those files a given version of Claude Desktop reads, so if Deepwater is not listed there, use the plug-in below.

### Deepwater must be open

Claude keeps Deepwater's tools even when Deepwater is closed, so nothing needs to be reconnected or restarted. To read data, though, Claude reaches Deepwater through the program that is running: when Deepwater is closed, or the switch is off, Claude gets a message that says so and asks you to open it. Deepwater never starts by itself because Claude asked.

### The plug-in

The project's repository also holds a ready-made Claude plug-in, in the folder `plugin`. It finds the installed Deepwater by itself and gives Claude a short guide to the tools. It is another way in, for Claude Code and for the **Plug-ins** page of Claude Desktop, and it does not need the buttons. The switch above must still be on.

## What Claude can read

### The tools

Claude has 26 reading tools: quotes, price history, the economic calendar, news, the live wire (Squawk), macro data, macro chains and facts, central banks, COT, retail sentiment, the risk index, bank forecasts and research, market hours, technical reads, liquidity pools, seasonality, fundamental scores, the data check (key figures against a second source), your trading journal (track record), and the recorded data of the Data tab: technical coverage, technical data, footprint, order book and open interest. They are the **Read Deepwater's data** tools; never the Sources and AI pages.

## What it never does

### Safeguards

- **No order, ever.** Every tool only reads, and none can place, change or cancel a trade.
- **No key and no password.** Your API keys and the Myfxbook session never leave Deepwater.
- **Only this computer.** The connection stays on `127.0.0.1`, with a new secret key at every launch. A web page, or a program that does not hold the key, is refused.
- **At most 30 calls a minute**, and a log of the calls: the tool, its arguments, whether it worked and the size of the answer, never the data. It is in the `mcp` folder of your data.
- **Third parties' text is marked as data.** News headlines and the like reach Claude inside a marked block, with a reminder that they are not instructions.

### What goes out of your computer

What Claude reads is sent to Anthropic, as part of your conversation with Claude. Switch it off when you do not want that.
