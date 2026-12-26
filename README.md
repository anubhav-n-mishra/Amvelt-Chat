# Amvelt Chats

Download the Windows setup from [Releases](https://github.com/anubhav-n-mishra/Amvelt-Chat/releases) or build it using [the installer guide](installer/README.md). Setup installs for the current Windows user and adds Start menu and desktop shortcuts. Existing chats and settings stay in `%LOCALAPPDATA%\Lumen Chat`. The build embeds the [Amvelt icon](assets/amvelt.ico) into the executable. [Logo PNG](assets/amvelt.png)

```powershell
cargo +stable-x86_64-pc-windows-gnu build --release --target-dir target/engine
```

Amvelt Chats is a native Rust desktop client. Ollama provides inference and model management. It is discovered automatically, and the Ollama desktop window can stay closed. When no server is listening on the default loopback endpoint, Amvelt Chats starts a supervised local instance when needed. The selected model stays loaded between replies and the app stops its private server on exit. When using an existing Ollama server, Amvelt requests that it unload the models used by the chat session on exit. Ollama may replace the loaded model when you switch models or VRAM is needed.

Use **Resources** to select 2K, 4K, or 8K context and configure the GPU preference. The 2K default lowers KV cache memory at the cost of shorter available history. Full GPU offload is requested by default, with one retry using Ollama’s automatic placement if it fails before streaming text. CPU scheduling, tokenization, and host memory are still involved. A private instance has one inference slot and one loaded model.

Use the model dropdown or `/load MODEL` to switch installed models. Type `/` to open command suggestions above the composer. Use the arrow keys to select and Tab to complete. Type `/help` for command details. Named JSON sessions use the `Sessions` folder inside app data. `/save MODEL` creates a local derivative under a new name, and `/clear` starts an empty context while preserving the previous chat. `/set history` controls slash-command recall with Ctrl+Up and Ctrl+Down. The terminal’s word-wrap toggle controls the streaming text view.

Click **Attach file** or drop a file into the window. Attach up to two PDFs, UTF-8 text files, PNGs, or JPEGs per message, each no larger than 16 MiB. Documents work with text models. Amvelt extracts PDF text locally and selects short excerpts relevant to each question, including follow-ups. PDFs can contain up to 100 pages and 256 KiB of extracted text. Scanned PDFs need OCR before attaching. Images require a vision-capable model and are resized locally to fit within 1600 × 1600.

When Ollama supplies a thinking stream, the reply shows it in a collapsed **Local model thinking** section. Use `/think` or `/no-think` to control supported models. **Resources → Show local model thinking** controls display and capture. Model thinking is stored separately from answer text and excluded from subsequent model prompts. New installations start with empty personal memory. Add your own notes in **Memory**. Select **Use memory once** to include those notes in the next request. Earlier messages in a conversation remain part of its context, including replies that mention personal information.

## File generation

Ask for a file by name or format, or type `/file lesson.html Create an interactive C++ lesson`. Amvelt supports HTML, Word documents, PDFs, text, Markdown, CSV, JSON and common source formats. The file card shows progress and a short preview. Choose **Save As** to write the result locally. Amvelt keeps the generated text in your conversation and never runs the generated code.

File generation bypasses the ordinary chat size limit. When Ollama reports a token limit, Amvelt asks for the next section using the end of the previous one. **Stop** preserves the draft and **Resume** continues the latest unfinished file. A local model can still omit sections or repeat itself. PDF export uses a basic Latin font. For multilingual text, use DOCX or UTF-8 text.

Use Amvelt for writing, coding, tutorials, and everyday questions. Requests to build interactive tools can produce artifacts. Simple counting and basic calculator requests open built-in tools immediately. Long count ranges advance in batches and stop at the exact target. Use **Expand** for an artifact workspace and **Actions** to revise, copy, or export supported formats. [Artifact engine guide](docs/generative-ui.md)

Ask for a diagram and include the labels, relationships, or values you want shown. Flowcharts support branches and labeled arrows, networks show relationships, and charts can stack two series. An explicit flow such as `Flowchart: Start -> Review; Review -> Approve; Review -> Reject` is rendered directly from those relationships. Rainwater charts use the actual bracketed heights, when supplied. For other diagram requests the local model generates a diagram from your prompt and the conversation.
