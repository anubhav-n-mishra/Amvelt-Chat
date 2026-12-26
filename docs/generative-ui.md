# Generative UI and artifacts

## Architecture and repository audit

The original app used egui and eframe with OpenGL, a blocking Ollama HTTP client on a background thread, a channel for streamed tokens, markdown rendering with egui_commonmark, and an atomic JSON store guarded by a process lock. The engine extends those same seams. User messages remain ordinary text. The app converts assistant delimiters into a sequence of text, artifact slots, and fallback blocks. Existing messages still deserialize with empty artifact fields and are hydrated when shown.

```mermaid
flowchart TD
    A[Local generation adapter] --> B[Incremental line parser]
    B --> C[CommonMark and text]
    B --> D[Protocol validation and repair]
    D --> E[Native component registry]
    D --> F[QuickJS job process]
    E --> G[State and visualization]
    F --> G
    G --> H[Versioned chat JSON]
    G --> I[Inline card or workspace]
```

```mermaid
sequenceDiagram
    participant U as User
    participant C as Chat
    participant M as Ollama
    participant P as Parser
    participant R as Artifact runtime
    participant S as Store
    U->>C: Send prompt
    C->>M: Stream response
    loop Text deltas
        M-->>P: Content fragments
        P-->>C: Text and pending status
    end
    P->>P: Validate complete blocks
    P-->>R: Validated program
    U->>R: Interact
    R->>R: Validate event and update state
    R-->>C: Render updated widgets
    R->>S: Checkpoint snapshot
    U->>C: Request revision
    C->>M: Send source and requested changes
    C->>S: Save validated version
```

## Framing

Use a line containing `:::ui` or `:::app`, followed by source and a line containing `:::`. Delimiters are recognized outside Markdown backtick and tilde fences. A response can contain multiple blocks separated by Markdown. An unfinished block is preserved as source and never instantiated. The parser accepts fragmented tokens and closing lines at end of stream. A complete malformed standalone UI can get one schema-constrained Ollama repair when its source is under 6,000 bytes. A small local normalization pass handles observed model variations, then the strict validator runs again. The user can inspect failures.

## Declarative protocol 1.0

```json
{
  "version": "1.0",
  "type": "interactive-ui",
  "title": "Budget",
  "state": {"hours": 12, "rate": 40},
  "computed": {"cost": "hours * rate"},
  "components": [
    {"type": "slider", "label": "Hours", "bind": "hours", "min": 0, "max": 80},
    {"type": "metric", "label": "Cost", "value": {"expression": "cost"}, "suffix": " USD"}
  ]
}
```

Required fields are `version`, `type`, `title`, and nonempty `components`. Optional fields are `state`, `computed`, and `tick`, each an object. State supports numbers, booleans, strings, and flat arrays of scalars. Keys are ASCII identifiers up to 48 bytes and cannot shadow reserved names `true`, `false`, `item`, or `x`. Use `i` carefully because a repeat shadows it for its children.

A component may define `label`, `tooltip`, and `when`. `when` evaluates truthiness before rendering. An expression property accepts a string expression, a literal scalar or flat array, or an object with exactly one `expression` key. Use `label` for literal display text. Use `'some text'` in expressions. `set` and `tick` map existing state names to expression strings. The dispatcher evaluates a batch against one snapshot and commits only after validating types, binding ranges and computed values. Input events expose the newly bound value to their action expressions.

### Registry

Widgets use the app’s theme and wrap controls at narrow widths. Give inputs and buttons meaningful labels and include units and a text summary for plots. Native buttons and inputs support keyboard focus. Chart inspection currently uses pointer hover.

| Type | Properties beyond common fields | Behavior |
|---|---|---|
| container, column, card | children | Vertical stack, with a tinted surface for cards |
| row, grid | children | Responsive columns that stack on narrow surfaces |
| tabs, accordion | children | Tabs use child labels, accordion uses its own label |
| scroll | children | Height-bounded vertical region |
| divider | None | Separator |
| repeat | value, children | Renders up to 64 items with scoped `item` and zero-based `i` |
| button | set | Applies the atomic action map |
| slider, number, stepper | bind, min, max, step, set | Numeric controls. Defaults 0–100, or ±1e9 for number. Default step 1 |
| range | bind, min, max, step, set | Two ordered slider endpoints in a two-number array |
| text-input | bind, set | Controls a string |
| date | bind, set | Year, month, and day controls for a YYYY-MM-DD string |
| checkbox, toggle | bind, set | Boolean controls |
| select, radio | bind, options, set | Scalar choices with the same type as the binding |
| metric, status, progress | value, suffix. Progress also supports max | Text, status, or bounded progress |
| text, code, math | optional value and suffix | Text or monospace. Math displays expression results and plain notation |
| table | columns, rows or value | Static rectangular rows or a reactive one-column array, virtualized vertically |
| line, bar, scatter, pie, histogram, heatmap | value, optional y | Draws an array of numbers, or evaluates y for each value scoped as x |
| tree | value | Binary search tree drawn from numeric insertion order |
| graph, network, flowchart | value, edges | Node labels and zero-based endpoint pairs |
| svg, canvas | shapes | Bounded rect, line, circle primitives |
| play, pause, reset, speed, forward, backward | None | Clock and step controls for root tick |
| timeline | controls | Optional list of the six control names, plus a scrubber for the first 512 steps |

Canvas commands are `[kind,x,y,a,b,#RRGGBB]` in 400×200 units. For line, a and b are end coordinates. For rect, they are width and height. For circle, a is radius. SVG export uses the current native drawing. Standalone HTML export applies to compatible declarative forms and metrics with scalar expressions. Its trusted interpreter consumes a serialized AST rather than evaluating source code.

### Expressions and state

Precedence from low to high is `||`, `&&`, equality, comparisons, addition and subtraction, multiplication/division/remainder, power, unary. Power associates to the right. Use parentheses to clarify grouping. Logical operators return booleans. `if(test,a,b)` evaluates only the selected branch. Arithmetic uses finite double-precision numbers. Invalid expressions, indices and unrepresentable results return errors.

Allowlisted functions include `min`, `max`, `clamp`, `pow`, `round`, `floor`, `ceil`, `sqrt`, `abs`, `sin`, `cos`, `log`, `log2`, `range(n)`, `len`, `at`, `split` for comma-separated numbers, `push`, `remove`, `swap`, `index`, `contains`, `sort`, `sum`, and `if`. Collection operations copy inputs. Missing indices return -1 from `index`. `remove` validates its index, so guard missing matches using `if`.

Computed declarations are topologically sorted, checked for cycles, and cached until state changes. Playback uses a bounded frame clock with time-based speed and reduced-motion scheduling. The active version’s state persists independently. Undo is in-session and bounded. The timeline previews a bounded replay from initial state or a forward step from the current state. State changes skip inference.

## Custom applications

```html
<app title="Click score">
  <button id="add">Add</button>
  <output id="score"/>
  <script><![CDATA[
  function update(state,event) {
    const score=(state.score || 0)+(event.id === "add" ? 1 : 0);
    return {state:{score},fields:{score}};
  }
  ]]></script>
</app>
```

The allowlisted XHTML subset includes app, div, section, headings via h2, p, span, native button, input, output, canvas, svg, rect, line, circle, inline style, and one script. The stylesheet implements limited text styling. Initialization sends `{"id":"init"}`. Buttons send their id. Inputs send id and value. Script returns an object with `state`, optional `fields` keyed by existing ids, and optional `canvas` commands. Canvas commands follow the native drawing format. Script sessions start fresh for each event. Persistent variables belong in the returned state.

The parent parses markup and renders native controls. The child gets only its script, state, and event. QuickJS loads no module resolver or host APIs and has no chat, secret, network, filesystem, parent DOM, or native IPC objects. A Windows job limits process count and commit, and the interpreter enforces heap, stack, and execution limits. Cancel or unmount drops the pending operation and terminates the child. No browser origin participates in in-app execution. The worker process still uses the Windows user token, so a native interpreter compromise would require OS-level sandbox hardening beyond the current job controls.

## Provider compatibility

| Provider | Status |
|---|---|
| Ollama | Delimited mixed streaming and JSON-schema repair. Tested with qwen-local |
| GGUF via Ollama | Via existing Ollama model management |
| llama.cpp, LM Studio, OpenAI-compatible or remote endpoints | No existing adapter for these servers. The artifact protocol can consume their text streams once an adapter is added |
| Custom grammar and tool calling | No separate strategies integrated |

The compact mixed-mode instruction lives in `src/artifact/prompt.txt`. Ollama structured output is attempted only for a bounded repair or explicit test. Requests preserve model portability through delimiters. Revisions send the current version and the requested change. They skip unrelated chat history and personal memory.

## Lifecycle, performance and tests

Artifacts carry stable identifiers, an active version pointer, and up to 16 revisions. Persistence extends the existing atomic chat save and retries are user-driven. Offscreen cards suspend playback and worker jobs and reuse a measured height. Tables virtualize rows. Source size is capped at 64 KiB per block with up to 12 artifacts and 256 KiB of block source per response. The schema caps depth, node count, collections, expressions, and visual commands. The worker caps heap at 12 MiB, stack at 256 KiB, execution at about 150 ms, process commit at 128 MiB and wall time at 1.2 seconds. These caps are currently application constants. Repaint requests for model text are coalesced. Native artifact work is synchronous and bounded.

```powershell
cargo +stable-x86_64-pc-windows-gnu test --release --offline --target-dir target/engine
cargo +stable-x86_64-pc-windows-gnu clippy --release --offline --target-dir target/engine --all-targets -- -D warnings
cargo +stable-x86_64-pc-windows-gnu test --release --target-dir target/engine --test generation generate_scenarios -- --ignored --nocapture
$env:LUMEN_CASES = "3,4,7"
$env:LUMEN_STRUCTURED = "1"
cargo +stable-x86_64-pc-windows-gnu test --release --target-dir target/engine --test generation generate_scenarios -- --ignored --nocapture
cargo +stable-x86_64-pc-windows-gnu test --release --offline --target-dir target/engine --test generation replay_scenarios -- --ignored --nocapture
```

The live harness stores fresh responses under `target`. A repeat run can yield different results. The replay reads actual model captures in `tests/fixtures` and exercises the parser, renderer, state transitions, and a live worker. Tests also cover invalid markup, missing host capabilities, runaway scripts, state reload and layout. To extend the registry, add a validated branch in `schema.rs`, native behavior in `render.rs` or drawing in `visual.rs`, tests at narrow and wide sizes, and the relevant instruction and documentation. Extend the worker interface only if a narrowly validated new message type is needed.

### Current scope limits

The native app is Windows desktop. Responsive widgets are tested at narrow widths, but there is no mobile client. Diagram layout and math formatting are basic. Charts use hover readouts and input-driven updates. The custom mode uses restricted XHTML and a native Canvas bridge, and browser DOM-oriented sites need adaptation. HTML export is limited to compatible declarative artifacts and custom source is exported as text. Chart export is SVG. Independent security review, stronger OS sandboxing, exhaustive accessibility verification, generic visualization workers and additional inference adapters remain outside the verified feature set.
